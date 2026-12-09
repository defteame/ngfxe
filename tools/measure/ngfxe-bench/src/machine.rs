// SPDX-License-Identifier: MPL-2.0

//! The machine a class runs, built from bytes (the die, the held snapshot, the camera's scene) and `run`'s options,
//! spelled as `ngfxe run` spells them (`--net off|gprs=1`, `--camera FILE|pattern|none`, `--keys STEP:KEY[:HOLD],…`,
//! `--audit`, `--dsp hle|lle`), and the bench's runner. Native `run` and the wasm module (`bench --wasm`) share it, so
//! both run one machine the same way; only the files and the clocks differ.

use ngfxe_assembly::config::DspSetup;
use ngfxe_assembly::{AnyNode, Assembled, BasicRunner, assemble};
use ngfxe_desc::Keypad;
#[cfg(not(target_arch = "wasm32"))]
use ngfxe_digest::fnv::FNV1A64_OFFSET;
use ngfxe_digest::fnv::fnv1a64;
#[cfg(not(target_arch = "wasm32"))]
use ngfxe_emu_core::build::{Accel, Spawner};
use ngfxe_emu_core::surface::{PhoneIo, Switch};
use ngfxe_emu_core::{DiagEvent, NodeId};
use ngfxe_emu_machine::{Audit, Cadence, Fire, Flow, MachineEvent, Runner, Sampling, Stats};
use ngfxe_emu_proto::options::DspChoice;
use ngfxe_emu_session::open::dct4::{self, Signatures, Spec};
use ngfxe_emu_session::open::program_asks;
use ngfxe_emu_session::{fold_mode, identity_list};
use ngfxe_emu_spec::count::parse_count_all;
use ngfxe_node_upp::config::CameraChoice;
use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_node_upp::surface::speed;
use ngfxe_part_camera::{ImageScene, Scene};
use ngfxe_vnet::VnetCell;

#[cfg(all(feature = "tiku", not(target_arch = "wasm32")))]
pub(crate) mod tiku;
mod xlat;

pub(crate) use xlat::env_knob_any;
#[cfg(not(target_arch = "wasm32"))]
use xlat::placed;
use xlat::set_xlat;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use xlat::{NATIVE_KNOBS, check_spec, knob_set, native_xlat, placement};
#[cfg(all(target_arch = "wasm32", feature = "dsp-lle"))]
pub(crate) use xlat::{Strict, check_spec, knobs};

/// `run`'s options. The speed levers (`--run-ahead` to `--xlat`) are run-time switches: the machine's state is the same
/// either way, so each lever's A/B runs in one binary.
#[derive(Default)]
pub(crate) struct Opts {
    /// The build (natively: a name in the dies' cache or a file; the wasm module is handed the die's bytes).
    pub(crate) build: Option<String>,
    /// The placement the machine's compiler threads start under (`placement()` if none; `run` sets one so its
    /// in-process A/B can switch it, `NGFXE_PAB`); native only.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) place: Option<ngfxe_host::placement::Placement>,
    /// Steps to run.
    pub(crate) steps: Option<u64>,
    /// The snapshot to start from (its path, which also names it in the restore's messages).
    pub(crate) snap_in: Option<String>,
    /// `--snapshot-out FILE`: the machine's D4SN snapshot at the run's end (for an A/B of two runs' end states).
    pub(crate) snap_out: Option<String>,
    /// `--snapshot-at STEP,…`: mid-run snapshots too, each at its step (the machine's count), beside
    /// `--snapshot-out`'s file as `<FILE>-<STEP>.snap` (native only).
    pub(crate) snap_at: Vec<u64>,
    /// `--hashes`: the sound the mixer rendered, the screen at the end and every line the machine reported, folded
    /// (FNV-1a 64) on a `hashes` line: what a person hears and sees, beside the state.
    pub(crate) hashes: bool,
    /// `--profile-in FILE` (native only): an earlier run's translator profile handed to LLE mode's DSP translator for a
    /// warm start (`UppNode::warm_dsp_xlat`), as the wasm module's `xlat_warm`.
    pub(crate) profile_in: Option<String>,
    /// `--profile-out FILE` (native only): the translator's profile at the run's end (`UppNode::dsp_xlat_profile`).
    pub(crate) profile_out: Option<String>,
    /// `--speed-every`.
    pub(crate) every: u64,
    /// The audit mode.
    pub(crate) audit: Audit,
    /// `--net`.
    pub(crate) net: Option<String>,
    /// `--camera`: a PPM's path, `pattern` or `none`.
    pub(crate) camera: Option<String>,
    /// `--keys`.
    pub(crate) keys: Option<String>,
    /// `--dsp lle`: LLE mode (default `hle`).
    pub(crate) lle: bool,
    /// The audit's negative control: the CTSI's due reported this many steps late.
    pub(crate) ctsi_late: u64,
    /// `--run-ahead off`: LLE mode's DSP-only batch runs the DSP to each step's boundary alone
    /// (`UppNode::set_run_ahead`).
    pub(crate) no_run_ahead: bool,
    /// `--spin-skip off`: run-ahead's runs interpret every iteration of a waiting loop (`UppNode::set_spin_skip`).
    pub(crate) no_spin_skip: bool,
    /// `--quiet-ports off`: every I/O access of the DSP is an event that touches its step (`UppNode::set_quiet_ports`).
    pub(crate) no_quiet_ports: bool,
    /// `--quiet-phases off`: the DSP-only batch's run ends at every due device phase (`UppNode::set_quiet_phases`; the
    /// in-process knob `QPHASES=off`).
    pub(crate) no_quiet_phases: bool,
    /// `--mcu-wait off`: LLE mode's interleaved batch interprets every iteration of the MCU's waiting loops
    /// (`UppNode::set_mcu_wait`).
    pub(crate) no_mcu_wait: bool,
    /// `--mcu-count off`: the interleaved batch interprets the MCU's counting loops instead of taking them in closed
    /// form (`UppNode::set_mcu_count`).
    pub(crate) no_mcu_count: bool,
    /// `--mcu-lead off`: the interleaved batch runs the MCU and the DSP one step at a time (`UppNode::set_mcu_lead`).
    pub(crate) no_mcu_lead: bool,
    /// `--mcu-blocks on`: the MCU's plain steps from its decoded block cache (`UppNode::set_mcu_blocks`; off by
    /// default).
    pub(crate) mcu_blocks: bool,
    /// `--dsp-sample off`: a TIKU node samples its DSPs after every MCU run and device phase, not only where an input
    /// can have moved (its speed switch `dsp-sample`).
    pub(crate) no_dsp_sample: bool,
    /// `--plain off`: every step the general step, no plain batch and no sleep skip (`Machine::set_general_only`): the
    /// reference the fast variants must equal, and `exact`'s reference for the plain batch.
    pub(crate) no_plain: bool,
    /// `--mcu-xlat on|off|check`: the MCU's code translated (`UppNode::set_mcu_xlat`), on as built natively; `check`
    /// is the lockstep, every translated run checked against the interpreter, which runs the steps. `None`: the
    /// machine's own.
    pub(crate) mcu_xlat: Option<ngfxe_node_upp::mcu_xlat::McuXlatMode>,
    /// `--mcu-xlat-sched SPEC` (the MCU side's schedules and levers, `mcu_setup_part`): blocks made on the machine's
    /// thread, at their `N`-th meeting, or each compile on the executor's thread held a pseudo-random 0..=MAXUS µs
    /// (native only), and so on.
    pub(crate) mcu_sched: Option<String>,
    /// `--xlat machine|off|safe|native|sched:SPEC|wire:SPEC|wire1:SPEC|thread:MAXUS[:SEED]`: what runs LLE mode's DSP
    /// code beside the interpreter (`UppNode::set_dsp_xlat`): the machine's own, none, or a translator of the bench's
    /// ([`Xlat`]).
    pub(crate) xlat: Xlat,
}

impl Opts {
    /// Whether the run's translator compiles on the machine's thread, or there is none; then everything the run counts
    /// is deterministic, the wait-loop skip's counts too ([`Proxy::waitloop`]). Native only: the browser's bench has
    /// no thread to compile on.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn one_thread(&self) -> bool {
        !matches!(self.xlat, Xlat::Machine | Xlat::Thread(..))
    }
}

/// `--xlat`: what runs the DSP's code in LLE mode beside the interpreter.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Xlat {
    /// The machine's own: natively the node's `xlat-native` (the desktop executor, compiling on a thread the bench
    /// starts, as in `ngfxe run`); in the wasm module the node's `xlat-wasm` (the browser executor, as in the web core).
    #[default]
    Machine,
    /// The interpreter alone.
    Off,
    /// The translator over its safe-Rust executor (the oracle: slower than the interpreter).
    Safe,
    /// The translator over the desktop executor (Cranelift: `ngfxe-xlat-native`; native only).
    Native,
    /// `sched:SPEC`: the desktop executor compiling at once, each block's code released on a schedule that delays,
    /// reorders or starves the compile queue (`ngfxe_xlat_testkit::sched`; native only). The machine's state must be
    /// the same under every schedule.
    Sched(ngfxe_xlat_testkit::sched::Schedule),
    /// `wire:SPEC`: as `sched:SPEC`, each block made through bytes as the browser's second worker makes it
    /// (`ngfxe_xlat_testkit::sched::Scheduled::through_wire`), compared with the in-process making; the report counts
    /// any that differ (native only).
    Wire(ngfxe_xlat_testkit::sched::Schedule),
    /// `wire1:SPEC`: as `wire:SPEC`, one round a making (a block ends before a bundle its copies lack), as the
    /// browser's second worker makes them.
    Wire1(ngfxe_xlat_testkit::sched::Schedule),
    /// `thread:MAXUS[:SEED]`: the desktop executor on its own compiler thread, as the machine's, each compile held a
    /// pseudo-random 0..=MAXUS µs first (seeded): the real queue starved by the host (native only).
    Thread(u64, u64),
}

/// `run`'s options from its arguments.
///
/// # Errors
///
/// An unknown option, a missing value or a count that does not parse.
pub(crate) fn opts(args: &[String]) -> Result<Opts, String> {
    let mut o = Opts::default();
    // the MCU translator's switches default to the environment, an argument overriding them (for a `classes --base`
    // whose head alone runs the translator: a base's bench knows neither variable)
    let mut env: Vec<String> = Vec::new();
    for (var, flag) in [
        ("NGFXE_MCU_XLAT", "--mcu-xlat"),
        ("NGFXE_MCU_XLAT_SCHED", "--mcu-xlat-sched"),
    ] {
        if let Ok(v) = std::env::var(var)
            && !v.is_empty()
        {
            env.extend([String::from(flag), v]);
        }
    }
    let args: Vec<String> = env.into_iter().chain(args.iter().cloned()).collect();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut value = || it.next().cloned().ok_or_else(|| format!("{a} needs a value"));
        let count = |s: String| parse_count_all(&s).ok_or_else(|| format!("{a} {s}: not a count"));
        match a.as_str() {
            "--steps" => o.steps = Some(count(value()?)?),
            "--speed-every" => o.every = count(value()?)?,
            "--snapshot-in" => o.snap_in = Some(value()?),
            "--snapshot-out" => o.snap_out = Some(value()?),
            "--snapshot-at" => {
                for v in value()?.split(',') {
                    o.snap_at.push(count(v.to_owned())?);
                }
                o.snap_at.sort_unstable();
            }
            "--hashes" => o.hashes = true,
            "--profile-in" => o.profile_in = Some(value()?),
            "--profile-out" => o.profile_out = Some(value()?),
            "--net" => o.net = Some(value()?),
            "--camera" => o.camera = Some(value()?),
            "--keys" => o.keys = Some(value()?),
            "--dsp" => {
                o.lle = match value()?.as_str() {
                    "hle" => false,
                    "lle" => true,
                    other => return Err(format!("--dsp {other}: the bench takes hle or lle")),
                }
            }
            "--quiet" => {}
            "--audit" => {
                let v = value()?;
                o.audit = match v.split_once(':').map_or((v.as_str(), None), |(a, b)| (a, Some(b))) {
                    ("full", None) => Audit::Full,
                    ("off", None) => Audit::Off,
                    ("sampled", every) => Audit::Sampled(Sampling {
                        every: match every {
                            None => Sampling::DEFAULT.every,
                            Some(e) => e.parse().map_err(|_| format!("--audit {v}: sampled:EVERY"))?,
                        },
                        exclude: ngfxe_node_upp::AUDIT_UNTICKED,
                        ..Sampling::DEFAULT
                    }),
                    _ => return Err(format!("--audit {v}: full, sampled[:EVERY] or off")),
                }
            }
            "--audit-control" => o.ctsi_late = count(value()?)?,
            "--run-ahead" => {
                o.no_run_ahead = match value()?.as_str() {
                    "on" => false,
                    "off" => true,
                    other => return Err(format!("--run-ahead {other}: on or off")),
                }
            }
            "--spin-skip" => {
                o.no_spin_skip = match value()?.as_str() {
                    "on" => false,
                    "off" => true,
                    other => return Err(format!("--spin-skip {other}: on or off")),
                }
            }
            "--quiet-ports" => {
                o.no_quiet_ports = match value()?.as_str() {
                    "on" => false,
                    "off" => true,
                    other => return Err(format!("--quiet-ports {other}: on or off")),
                }
            }
            "--quiet-phases" => {
                o.no_quiet_phases = match value()?.as_str() {
                    "on" => false,
                    "off" => true,
                    other => return Err(format!("--quiet-phases {other}: on or off")),
                }
            }
            "--mcu-wait" => {
                o.no_mcu_wait = match value()?.as_str() {
                    "on" => false,
                    "off" => true,
                    other => return Err(format!("--mcu-wait {other}: on or off")),
                }
            }
            "--mcu-count" => {
                o.no_mcu_count = match value()?.as_str() {
                    "on" => false,
                    "off" => true,
                    other => return Err(format!("--mcu-count {other}: on or off")),
                }
            }
            "--mcu-lead" => {
                o.no_mcu_lead = match value()?.as_str() {
                    "on" => false,
                    "off" => true,
                    other => return Err(format!("--mcu-lead {other}: on or off")),
                }
            }
            "--dsp-sample" => {
                o.no_dsp_sample = match value()?.as_str() {
                    "on" => false,
                    "off" => true,
                    other => return Err(format!("--dsp-sample {other}: on or off")),
                }
            }
            "--mcu-blocks" => {
                o.mcu_blocks = match value()?.as_str() {
                    "on" => true,
                    "off" => false,
                    other => return Err(format!("--mcu-blocks {other}: on or off")),
                }
            }
            "--plain" => {
                o.no_plain = match value()?.as_str() {
                    "on" => false,
                    "off" => true,
                    other => return Err(format!("--plain {other}: on or off")),
                }
            }
            "--mcu-xlat-sched" => o.mcu_sched = Some(value()?),
            "--mcu-xlat" => {
                use ngfxe_node_upp::mcu_xlat::McuXlatMode;
                o.mcu_xlat = Some(match value()?.as_str() {
                    "on" => McuXlatMode::On,
                    "off" => McuXlatMode::Off,
                    "check" => McuXlatMode::Check,
                    other => return Err(format!("--mcu-xlat {other}: on, off or check")),
                });
            }
            "--xlat" => {
                o.xlat = match value()?.as_str() {
                    "machine" => Xlat::Machine,
                    "off" => Xlat::Off,
                    "safe" => Xlat::Safe,
                    "native" => Xlat::Native,
                    other if let Some(spec) = other.strip_prefix("sched:") => Xlat::Sched(
                        ngfxe_xlat_testkit::sched::Schedule::parse(spec).map_err(|e| format!("--xlat {e}"))?,
                    ),
                    other if let Some(spec) = other.strip_prefix("wire1:") => Xlat::Wire1(
                        ngfxe_xlat_testkit::sched::Schedule::parse(spec).map_err(|e| format!("--xlat {e}"))?,
                    ),
                    other if let Some(spec) = other.strip_prefix("wire:") => {
                        Xlat::Wire(ngfxe_xlat_testkit::sched::Schedule::parse(spec).map_err(|e| format!("--xlat {e}"))?)
                    }
                    other if let Some(spec) = other.strip_prefix("thread:") => {
                        let mut it = spec.split(':').map(str::parse::<u64>);
                        match (it.next(), it.next(), it.next()) {
                            (Some(Ok(us)), None, None) => Xlat::Thread(us, 1),
                            (Some(Ok(us)), Some(Ok(seed)), None) => Xlat::Thread(us, seed),
                            _ => return Err(format!("--xlat {other}: thread:MAXUS[:SEED]")),
                        }
                    }
                    other => {
                        return Err(format!(
                            "--xlat {other}: machine, off, safe, native, sched:SPEC, wire:SPEC, wire1:SPEC or thread:MAXUS[:SEED]"
                        ));
                    }
                }
            }
            s if !s.starts_with("--") && o.build.is_none() => o.build = Some(s.to_owned()),
            other => return Err(format!("unknown argument `{other}`")),
        }
    }
    Ok(o)
}

/// A binary PPM (P6, maxval 255) as a scene named `name` (the `--camera` spelling).
///
/// # Errors
///
/// The bytes are not such a PPM.
pub(crate) fn scene(b: &[u8], name: &str) -> Result<ImageScene, String> {
    let bad = || format!("{name}: not a binary PPM with maxval 255");
    // four white-space separated fields, then one white-space byte, then the pixels
    let mut fields = Vec::new();
    let mut i = 0usize;
    while fields.len() < 4 {
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        let s = i;
        while i < b.len() && !b[i].is_ascii_whitespace() {
            i += 1;
        }
        if s == i {
            return Err(bad());
        }
        fields.push(String::from_utf8_lossy(&b[s..i]).into_owned());
    }
    i += 1;
    let num = |k: usize| fields[k].parse::<u32>().map_err(|_| bad());
    if fields[0] != "P6" || num(3)? != 255 {
        return Err(bad());
    }
    let (w, h) = (num(1)?, num(2)?);
    let px = b.get(i..).ok_or_else(bad)?;
    ImageScene::new(name, w, h, px.to_vec().into_boxed_slice()).ok_or_else(bad)
}

/// The board's keypad: its key set, as the session reads it (`ngfxe_assembly::keypad_of`).
fn keypad(board: &ngfxe_desc::Board) -> Option<&'static Keypad> {
    ngfxe_assembly::keypad_of(board)
}

/// Whether the machine hashes its die (the session's rule, `ngfxe-emu-session`'s `open::build`): when a snapshot is
/// restored (`restoring`) or written (`--snapshot-out`, `--snapshot-at`). A snapshot written without it records its die
/// as 0, which no restore accepts.
fn die_hash_wanted(o: &Opts, restoring: bool) -> bool {
    restoring || o.snap_out.is_some()
}

/// The machine `o` asks for on `die`: assembled quiet (the models' lines not formatted, as the A side's `--quiet`), in
/// LLE mode as the session builds it for `--dsp lle` (the one fabric; the options identity with the mode folded and the
/// version-3 identity list, so `ngfxe run --dsp lle`'s held snapshots restore), `snapshot` restored when given, `scene`
/// in front of the camera when `--camera` names a file, the keys queued, the audit mode set.
///
/// # Errors
///
/// An option the bench does not take, a scene that is not a PPM, the machine's refusal (of the die or the snapshot),
/// a key the board lacks.
pub(crate) fn build(
    die: &[u8],
    o: &Opts,
    snapshot: Option<&[u8]>,
    scene_ppm: Option<&[u8]>,
) -> Result<Box<Assembled>, String> {
    // a TIKU die: its own opener, the session's machine for `--dsp lle` (`machine/tiku.rs`)
    #[cfg(all(feature = "tiku", not(target_arch = "wasm32")))]
    if tiku::reads_as(die) {
        let a = tiku::assemble_tiku(die, o, snapshot.is_some())?;
        return finish(a, o, snapshot);
    }
    // the die opened as the session opens it: the board its identity resolves to, the media laid
    let spec = Spec::flash("final.nor", die);
    let mut opened = dct4::resolve(&spec, None)
        .and_then(|r| dct4::lay(r, &spec, Signatures::default()))
        .map_err(|e| e.to_string())?;
    let mut req = opened.request();
    req.die_hash = die_hash_wanted(o, snapshot.is_some());
    // what the die's DSP program asks of the memories, by the session's one rule: its build's MDI layout, and the top
    // bank whole on the one fabric where its reset handler copies into it
    let asks = program_asks(&req.resolved, o.lle, req.media.media.first().map(|m| &*m.bytes));
    let options = req.knobs.upp_mut().ok_or("the bench builds the UPP's boards")?;
    options.run.quiet = true;
    options.mailbox = asks.mailbox;
    if o.lle {
        options.dsp = DspSetup::Lle;
        // the one rule (`DspSetup::memory_map`), as the session's
        options.memory = options.dsp.memory_map(asks.top_bank);
        // the machine's translator compiles on its own threads, placed as `ngfxe run`'s
        #[cfg(not(target_arch = "wasm32"))]
        if o.xlat == Xlat::Machine {
            let place = o.place.clone().unwrap_or_else(placement);
            req.accel = Accel::new(Some(Spawner::new(move |job| placed(&place, job))));
        }
    }
    match o.net.as_deref() {
        None => {}
        Some("off") => req.world.cell = None,
        Some("gprs=1") => {
            req.world.cell = Some(VnetCell {
                gprs: true,
                ..VnetCell::default()
            });
        }
        // the codec the network assigns a call (LLE mode's burst-level network: the AMR call)
        Some(spec) if let Some(name) = spec.strip_prefix("codec=") => {
            options.air.codec = ngfxe_emu_proto::options::SpeechCodec::from_name(name)
                .map(ngfxe_bts::speech::Codec::from)
                .ok_or_else(|| format!("--net {spec}: fr, efr, amr12.2 … amr4.75"))?;
        }
        Some(other) => return Err(format!("--net {other}: the bench takes off, gprs=1 or codec=NAME")),
    }
    match o.camera.as_deref() {
        None | Some("pattern") => {}
        Some("none") => {
            options.camera = CameraChoice::None;
            req.spellings.camera = String::from("none");
        }
        Some(file) => {
            let ppm = scene_ppm.ok_or_else(|| format!("--camera {file}: the scene's bytes were not given"))?;
            let s = scene(ppm, file)?;
            options.camera = CameraChoice::Scene(Scene::Image(s), file.to_owned());
            req.spellings.camera = file.to_owned();
        }
    }
    let mut a = assemble(req).map(Box::new).map_err(|e| e.to_string())?;
    if o.lle {
        a.id.options = fold_mode(a.id.options, DspChoice::Lle.name());
        let list = identity_list(&a.id, &DspChoice::Lle, a.behaviour());
        a.machine.set_identity(list);
    }
    finish(a, o, snapshot)
}

/// The assembled machine `a` made ready to run as `o` asks: `snapshot` restored when given, the keys queued, the audit
/// mode set, the speed switches and the translators' lab set through the node's surface (a switch the node lacks is
/// left alone).
///
/// # Errors
///
/// The machine's refusal of the snapshot, a key the board lacks, a translator setting the node refuses.
fn finish(mut a: Box<Assembled>, o: &Opts, snapshot: Option<&[u8]>) -> Result<Box<Assembled>, String> {
    if let Some(bytes) = snapshot {
        let name = o.snap_in.as_deref().unwrap_or("the snapshot");
        a.machine.restore(bytes, &a.id, name).map_err(|e| e.to_string())?;
    }
    if let Some(spec) = &o.keys {
        let pad = keypad(a.resolved.board).ok_or("the board has no keypad")?;
        let lookup = |name: &str| {
            let id = ngfxe_emu_script::keys::id_of(pad, name)?;
            let k = pad.keys.get(usize::from(id.0))?;
            Some((id, ngfxe_emu_session::spec::key_kind(k)))
        };
        let ev = ngfxe_emu_session::spec::parse_keys(spec, lookup).ok_or_else(|| format!("--keys {spec}"))?;
        for e in ev {
            let events = ngfxe_emu_script::keys::inputs_of(pad, a.surface.nodes(), e.key, e.at, e.down);
            if events.is_empty() {
                return Err(String::from("a key the board lacks"));
            }
            for k in events {
                a.machine.push_input(k);
            }
        }
    }
    a.machine.audit_mode(o.audit);
    a.machine.set_general_only(o.no_plain);
    // the speed switches and the audit's control through the node's surface
    let node = a.machine.step_node_mut();
    if o.ctsi_late != 0 {
        let _ = node.set_switch(Switch::DueLate(o.ctsi_late));
    }
    for (switch, on) in [
        (speed::RUN_AHEAD, !o.no_run_ahead),
        (speed::SPIN_SKIP, !o.no_spin_skip),
        (speed::QUIET_PORTS, !o.no_quiet_ports),
        // The quiet device phases inside the run (the knob QPHASES=off as well)
        (
            speed::QUIET_PHASES,
            !o.no_quiet_phases && env_knob_any("QPHASES").as_deref() != Some("off"),
        ),
        (speed::MCU_WAIT, !o.no_mcu_wait),
        (speed::MCU_COUNT, !o.no_mcu_count),
        (speed::MCU_LEAD, !o.no_mcu_lead),
        (speed::MCU_BLOCKS, o.mcu_blocks),
    ] {
        let _ = node.set_speed(switch, on);
    }
    // the translator's lab: the UPP node's own (`machine/xlat.rs`)
    if let Some(n) = node.upp_mut() {
        set_xlat(n, o)?;
        // the MCU's translator, made as its schedule says
        if o.mcu_xlat.is_some() || o.mcu_sched.is_some() {
            // a schedule alone: the node's own mode (on as built natively)
            let m = o.mcu_xlat.unwrap_or_else(|| n.mcu_xlat_mode());
            let setup = mcu_setup(o.mcu_sched.as_deref())?;
            n.set_mcu_xlat_with(m, setup).map_err(|e| format!("--mcu-xlat: {e}"))?;
        }
    }
    Ok(a)
}

/// `--mcu-xlat-sched`'s setup (the exactness sweep's schedules for the MCU side).
///
/// # Errors
///
/// A schedule this build does not know.
fn mcu_setup(spec: Option<&str>) -> Result<ngfxe_node_upp::mcu_xlat::McuXlatSetup, String> {
    let mut s = ngfxe_node_upp::mcu_xlat::McuXlatSetup::default();
    // the parts, comma-separated (the makings' levers beside the schedules)
    for part in spec.into_iter().flat_map(|p| p.split(',')) {
        mcu_setup_part(&mut s, part)?;
    }
    Ok(s)
}

/// One part of `--mcu-xlat-sched` into `s`: `here`, `hot:N`, `held:MAXUS[:SEED]`, `clean:0|1`, `widths:0|1`,
/// `rounds:0|1`, `opt:none|speed|speed_and_size`, `ra:backtracking|single_pass`, `phases:0|1`,
/// `arena:sealed|packed|off`, `follow:0|1|2`, `split:0|1`, `resumes:0|1`, `decline:N` (a key whose runs make under N
/// steps each declined for a while; 0 never), `heads:0|1` (a run offered only at a head, on as built).
fn mcu_setup_part(s: &mut ngfxe_node_upp::mcu_xlat::McuXlatSetup, part: &str) -> Result<(), String> {
    let flag = |v: &str| match v {
        "0" => Ok(false),
        "1" => Ok(true),
        _ => Err(format!("--mcu-xlat-sched {part}: 0 or 1")),
    };
    match part {
        "here" => s.here = true,
        h if let Some(v) = h.strip_prefix("clean:") => s.clean = flag(v)?,
        h if let Some(v) = h.strip_prefix("widths:") => s.widths = Some(flag(v)?),
        h if let Some(v) = h.strip_prefix("rounds:") => s.rounds = flag(v)?,
        h if let Some(v) = h.strip_prefix("phases:") => s.phases = flag(v)?,
        h if let Some(v) = h.strip_prefix("split:") => s.split = flag(v)?,
        h if let Some(v) = h.strip_prefix("resumes:") => s.resumes = flag(v)?,
        h if let Some(v) = h.strip_prefix("heads:") => s.heads = flag(v)?,
        h if let Some(v) = h.strip_prefix("follow:") => {
            s.follow = match v {
                "0" => 0,
                "1" => 1,
                "2" => 2,
                _ => return Err(format!("--mcu-xlat-sched {h}: follow:0|1|2")),
            };
        }
        h if let Some(v) = h.strip_prefix("arena:") => {
            s.arena = Some(match v {
                "sealed" => "sealed",
                "packed" => "packed",
                "off" => "off",
                _ => return Err(format!("--mcu-xlat-sched {h}: arena:sealed|packed|off")),
            });
        }
        h if let Some(v) = h.strip_prefix("opt:") => {
            s.cranelift.0 = Some(match v {
                "none" => "none",
                "speed" => "speed",
                "speed_and_size" => "speed_and_size",
                _ => return Err(format!("--mcu-xlat-sched {h}: opt:none|speed|speed_and_size")),
            });
        }
        h if let Some(v) = h.strip_prefix("ra:") => {
            s.cranelift.1 = Some(match v {
                "backtracking" => "backtracking",
                "single_pass" => "single_pass",
                _ => return Err(format!("--mcu-xlat-sched {h}: ra:backtracking|single_pass")),
            });
        }
        h if let Some(n) = h.strip_prefix("hot:") => {
            s.hot = n.parse().map_err(|_| format!("--mcu-xlat-sched {h}: hot:N"))?;
        }
        h if let Some(n) = h.strip_prefix("decline:") => {
            s.decline = n.parse().map_err(|_| format!("--mcu-xlat-sched {h}: decline:N"))?;
        }
        // the browser executor's levers
        h if let Some(v) = h.strip_prefix("wait:") => {
            s.wasm_interpret_waiting = match v {
                "interp" => true,
                "safe" => false,
                _ => return Err(format!("--mcu-xlat-sched {h}: wait:interp|safe")),
            };
        }
        h if let Some(n) = h.strip_prefix("batch:") => {
            s.wasm_batch = Some(n.parse().map_err(|_| format!("--mcu-xlat-sched {h}: batch:N"))?);
        }
        h if let Some(n) = h.strip_prefix("flush:") => {
            s.wasm_flush_after = Some(n.parse().map_err(|_| format!("--mcu-xlat-sched {h}: flush:N"))?);
        }
        h if let Some(n) = h.strip_prefix("start:") => {
            s.start = n.parse().map_err(|_| format!("--mcu-xlat-sched {h}: start:STEP"))?;
        }
        h if let Some(n) = h.strip_prefix("regroup:") => {
            s.wasm_regroup_after = Some(n.parse().map_err(|_| format!("--mcu-xlat-sched {h}: regroup:N"))?);
        }
        #[cfg(not(target_arch = "wasm32"))]
        h if let Some(rest) = h.strip_prefix("held:") => {
            let mut p = rest.split(':');
            let us: u64 = p
                .next()
                .and_then(|v| v.parse().ok())
                .ok_or(format!("--mcu-xlat-sched {h}"))?;
            let seed: u64 = p
                .next()
                .map_or(Some(1), |v| v.parse().ok())
                .ok_or(format!("--mcu-xlat-sched {h}"))?;
            crate::run::hold_compiles(us, seed);
            s.clock = Some(crate::run::held_clock);
        }
        other => {
            return Err(format!(
                "--mcu-xlat-sched {other}: here, hot:N, held:US[:SEED], clean:, widths:, rounds:, opt: or ra:"
            ));
        }
    }
    Ok(())
}

/// What the bench's runner does on the network pump's cadence (every 4,096 steps): natively the speed report, in
/// wasm nothing (the caller times the calls).
pub(crate) trait Pump {
    /// The pump ran at `steps`.
    fn pump(&mut self, steps: u64);
}

impl Pump for () {
    fn pump(&mut self, _steps: u64) {}
}

/// The bench's runner: the assembly's cadences with nothing kept (a long run's lines are counted, not stored), and
/// `P` on the network pump's cadence.
pub(crate) struct BenchRunner<P> {
    inner: BasicRunner,
    /// The pump's hook.
    pub(crate) pump: P,
    /// The lines the machine reported.
    pub(crate) lines: u64,
    /// `--hashes`: the sound rendered and the lines reported, folded (FNV-1a 64) — `None` when not asked.
    pub(crate) folds: Option<(u64, u64)>,
}

impl<P: Pump> BenchRunner<P> {
    /// The runner, quiet.
    pub(crate) fn new(pump: P) -> BenchRunner<P> {
        BenchRunner {
            inner: BasicRunner {
                quiet: true,
                ..BasicRunner::default()
            },
            pump,
            lines: 0,
            folds: None,
        }
    }

    /// The samples the mixer rendered (`run`'s report, native).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn samples(&self) -> u64 {
        self.inner.samples
    }

    /// `--hashes`: the sound rendered and the lines reported folded from here on ([`BenchRunner::folds`]); `run`'s and
    /// `exact`'s, native.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn fold(&mut self) {
        self.inner.keep_pcm = true;
        self.folds = Some((FNV1A64_OFFSET, FNV1A64_OFFSET));
    }
}

impl<P: Pump> Runner<AnyNode> for BenchRunner<P> {
    fn fire(&mut self, nodes: &mut [AnyNode], f: &mut Fire<'_>) -> Flow {
        let flow = self.inner.fire(nodes, f);
        self.inner.lines.clear();
        if let Some((pcm, _)) = self.folds.as_mut() {
            for v in self.inner.pcm.drain(..) {
                *pcm = fnv1a64(*pcm, &v.to_le_bytes());
            }
        }
        if f.cadence == Cadence::Network {
            self.pump.pump(f.steps);
        }
        flow
    }
    fn diag(&mut self, _: NodeId, d: &DiagEvent) {
        if let Some((_, lines)) = self.folds.as_mut() {
            *lines = fnv1a64(
                *lines,
                format!(
                    "{d}
"
                )
                .as_bytes(),
            );
        }
        self.lines += 1;
    }
    fn event(&mut self, e: &MachineEvent<'_>) {
        self.inner.event(e);
        for l in self.inner.lines.drain(..) {
            println!("{}", l.text);
        }
    }
}

/// The deterministic proxy of a stretch: counts that do not depend on the host, so a cost hidden in the timing's noise
/// still shows. The same binary on the same stretch prints the same proxy, and a change that makes the machine do more
/// work (fewer plain steps, more general ones, more bus accesses) moves it exactly. It goes beside the timing, never
/// instead of it.
///
/// | Key | Counts | Source |
/// |---|---|---|
/// | `steps` | steps run | the machine's step count |
/// | `general` | general steps: each is one device-phase call (the step's item 18) | `Stats::general_steps` |
/// | `sleeping` | … of which the sleeping variant ran between its skips | `Stats::sleeping_steps` |
/// | `plain`, `batches` | steps in plain batches, and the batches | `Stats::plain_steps`, `plain_batches` |
/// | `skips`, `skipped` | sleep skips, and the steps they skipped | `Stats::sleep_skips`, `sleep_skipped` |
/// | `reads`, `writes`, `faults` | bus accesses that decoded, read and written, and faulting ones | the MCU space's counters (`n_reads`, `n_writes`, `n_unmapped`) |
/// | `posted`, `drained` | deferred effects posted and applied | the context's counters (`n_defer_posted`, `n_defer_drained`) |
/// | `phases` | device phases that did work: past the quiet window's early return, those a plain batch enters, the audit's forced ones | the UPP node's `device_phases` (not state) |
/// | `item16b` | the other agents' runs in the step's item 16b: 0 without a running agent 1 | `Stats::item16b` |
/// | `dspbatches`, `dspsteps`, `dspinstr` | LLE mode only: the DSP-only batches and their steps, and the instructions the Lead3 retired | `Stats::dsp_batches`, `dsp_batch_steps`; the core's `instret` |
/// | `dspruns` | LLE mode only: agent 1's runs — the times the machine ran the Lead3 and it stopped again (each step's item 16b without run-ahead; each run to the next event with it); the same whatever the translator ran | `ngfxe_subsys_lead3::agent::AgentStats::runs` |
///
/// **The wait-loop skip's counts** (`dspskips`, `dspskipped`: the skips and the instructions they passed over,
/// `ngfxe_cpu_c55x::Lead3::spun`) go on their own `waitloop` line ([`Proxy::waitloop`]). The skip meets only the waiting
/// loops the interpreter runs, and which those are depends on which blocks the translator has compiled, so while it
/// compiles on its own thread they follow that thread's timing (the machine's state does not). Compiled on the
/// machine's thread (`--xlat native`, the wasm module's worker) or not at all, they are deterministic and compared.
///
/// **The MCU translator's effect**: with its blocks made on their own threads, which steps run translated follows those
/// threads' timing, and so do agent 1's runs and the device phases that did work (`dspruns`, `phases`), as the runs end
/// at the waiting loops' heads, whose virtual stretches run agent 1 ahead. The machine's state does not (the lockstep,
/// `bench exact`). These counts then move to the `waitloop` line, reported but not compared; with blocks made on the
/// machine's thread (`--mcu-xlat-sched here`) or no MCU translator they stay in the proxy.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Proxy {
    pub(crate) steps: u64,
    pub(crate) general: u64,
    pub(crate) sleeping: u64,
    pub(crate) plain: u64,
    pub(crate) batches: u64,
    pub(crate) skips: u64,
    pub(crate) skipped: u64,
    pub(crate) reads: u64,
    pub(crate) writes: u64,
    pub(crate) faults: u64,
    pub(crate) posted: u64,
    pub(crate) drained: u64,
    pub(crate) phases: u64,
    pub(crate) item16b: u64,
    /// LLE mode's: the DSP-only batches, their steps, the Lead3's instructions, agent 1's runs (`None` in any other
    /// mode).
    pub(crate) dsp: Option<(u64, u64, u64, u64)>,
    /// LLE mode's: the wait-loop skip's skips and the instructions they passed over ([`Proxy::waitloop`]'s line).
    pub(crate) spun: Option<(u64, u64)>,
    /// The MCU translator makes its blocks on its own threads: `dspruns` and `phases` reported on
    /// the `waitloop` line, not compared.
    pub(crate) mcu_away: bool,
    /// A TIKU node's: the MCU's instructions and each DSP's instructions retired (`None` on any other node).
    pub(crate) tiku: Option<[u64; 3]>,
}

/// The `waitloop` line's word when its counts are deterministic (the A/A compares them).
pub(crate) const WAITLOOP_COMPARED: &str = "(compared)";
/// … and when the translator's compiler thread's timing moves them (reported, not compared).
pub(crate) const WAITLOOP_REPORTED: &str = "(reported, not compared: the translator compiles on a thread of its own)";

impl Proxy {
    /// The machine's counters as they stand (the saved ones — the space's, the context's — count from power-on; the
    /// machine's `Stats` from this process's start): take one before the stretch and one after, and [`Proxy::since`].
    pub(crate) fn now(a: &Assembled) -> Proxy {
        let st = a.machine.stats();
        let mut p = Proxy {
            steps: a.machine.steps(),
            general: st.general_steps,
            sleeping: st.sleeping_steps,
            plain: st.plain_steps,
            batches: st.plain_batches,
            skips: st.sleep_skips,
            skipped: st.sleep_skipped,
            item16b: st.item16b,
            ..Proxy::default()
        };
        if let Some(n) = a.machine.nodes().first().and_then(AnyNode::upp) {
            let f = n.fab();
            let (v, c) = (f.view().counters(), f.ctx().fx.counters());
            p.reads = v.n_reads;
            p.writes = v.n_writes;
            p.faults = v.n_unmapped;
            p.posted = c.n_defer_posted;
            p.drained = c.n_defer_drained;
            p.phases = n.device_phases();
            p.dsp = n.lle().map(|l| {
                (
                    st.dsp_batches,
                    st.dsp_batch_steps,
                    l.agent.core().instret(),
                    l.agent.stats().runs,
                )
            });
            p.spun = n.lle().map(|l| {
                let s = l.agent.core().spun();
                (s.skips, s.instructions)
            });
            p.mcu_away = n.mcu_xlat_away();
        }
        #[cfg(all(feature = "tiku", not(target_arch = "wasm32")))]
        if let Some((insns, [r, w, f])) = tiku::counts(a) {
            (p.reads, p.writes, p.faults) = (r, w, f);
            p.tiku = Some(insns);
        }
        p
    }

    /// The counts of the stretch from `before` to `self`.
    pub(crate) fn since(&self, before: &Proxy) -> Proxy {
        let d = |a: u64, b: u64| a.wrapping_sub(b);
        Proxy {
            steps: d(self.steps, before.steps),
            general: d(self.general, before.general),
            sleeping: d(self.sleeping, before.sleeping),
            plain: d(self.plain, before.plain),
            batches: d(self.batches, before.batches),
            skips: d(self.skips, before.skips),
            skipped: d(self.skipped, before.skipped),
            reads: d(self.reads, before.reads),
            writes: d(self.writes, before.writes),
            faults: d(self.faults, before.faults),
            posted: d(self.posted, before.posted),
            drained: d(self.drained, before.drained),
            phases: d(self.phases, before.phases),
            item16b: d(self.item16b, before.item16b),
            dsp: match (self.dsp, before.dsp) {
                (Some(a), Some(b)) => Some((d(a.0, b.0), d(a.1, b.1), d(a.2, b.2), d(a.3, b.3))),
                _ => None,
            },
            spun: match (self.spun, before.spun) {
                (Some(a), Some(b)) => Some((d(a.0, b.0), d(a.1, b.1))),
                _ => None,
            },
            mcu_away: self.mcu_away,
            tiku: match (self.tiku, before.tiku) {
                (Some(a), Some(b)) => Some([d(a[0], b[0]), d(a[1], b[1]), d(a[2], b[2])]),
                _ => None,
            },
        }
    }

    /// `run`'s line: `proxy     steps=N general=G … phases=P item16b=I`, in LLE mode `… dspbatches=B dspsteps=S
    /// dspinstr=D dspruns=R` after it, on a TIKU node `… mcuinstr=M cdspinstr=C adspinstr=A` — the deterministic proxy,
    /// compared run against run.
    pub(crate) fn line(&self) -> String {
        let dsp = self.dsp.map_or_else(String::new, |(b, s, i, r)| {
            if self.mcu_away {
                format!(" dspbatches={b} dspsteps={s} dspinstr={i}")
            } else {
                format!(" dspbatches={b} dspsteps={s} dspinstr={i} dspruns={r}")
            }
        });
        let phases = if self.mcu_away {
            String::new()
        } else {
            format!(" phases={}", self.phases)
        };
        let tiku = self.tiku.map_or_else(String::new, |[m, c, a]| {
            format!(" mcuinstr={m} cdspinstr={c} adspinstr={a}")
        });
        format!(
            "proxy     steps={} general={} sleeping={} plain={} batches={} skips={} skipped={} reads={} writes={} \
             faults={} posted={} drained={}{phases} item16b={}{dsp}{tiku}",
            self.steps,
            self.general,
            self.sleeping,
            self.plain,
            self.batches,
            self.skips,
            self.skipped,
            self.reads,
            self.writes,
            self.faults,
            self.posted,
            self.drained,
            self.item16b
        )
    }

    /// LLE mode's `waitloop  dspskips=K dspskipped=I` line ([`Proxy`]'s docs), `None` in any other mode. It says
    /// `compared` when the translator compiles on the machine's thread or there is none (the counts are then the same
    /// run after run), else that it is reported, not compared ([`WAITLOOP_REPORTED`]).
    pub(crate) fn waitloop(&self, compared: bool) -> Option<String> {
        self.spun.map(|(k, i)| {
            // the MCU translator's timing's counts, when its blocks are made away
            let mcu = match (self.mcu_away, self.dsp) {
                (true, Some((_, _, _, r))) => format!(" dspruns={r} phases={}", self.phases),
                (true, None) => format!(" phases={}", self.phases),
                (false, _) => String::new(),
            };
            format!(
                "waitloop  dspskips={k} dspskipped={i}{mcu} {}",
                if compared && !self.mcu_away {
                    WAITLOOP_COMPARED
                } else {
                    WAITLOOP_REPORTED
                }
            )
        })
    }
}

/// The variants' counts after a run, in `run`'s words.
pub(crate) fn counts(st: &Stats, lines: u64) -> String {
    format!(
        "speed     the sleep skipped {} time(s), {} steps in all; {} plain step(s) in {} batch(es); {} general \
         step(s), {} sleeping; {} audited; {} line(s)",
        st.sleep_skips,
        st.sleep_skipped,
        st.plain_steps,
        st.plain_batches,
        st.general_steps,
        st.sleeping_steps,
        st.audited,
        lines
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ppm_parses_and_a_bad_one_is_named() {
        let mut ppm = b"P6\n2 1\n255\n".to_vec();
        ppm.extend_from_slice(&[1, 2, 3, 4, 5, 6]);
        assert_eq!(scene(&ppm, "s.ppm").unwrap().size(), (2, 1));
        assert!(scene(b"P5\n2 1\n255\n\0\0", "g.pgm").unwrap_err().starts_with("g.pgm:"));
    }

    #[test]
    fn the_options_parse_in_ngfxe_run_spelling() {
        let args: Vec<String> = "b --steps 4M --net gprs=1 --audit sampled:8 --quiet"
            .split(' ')
            .map(str::to_owned)
            .collect();
        let o = opts(&args).unwrap();
        assert_eq!((o.build.as_deref(), o.steps), (Some("b"), Some(4_000_000)));
        assert!(matches!(o.audit, Audit::Sampled(s) if s.every == 8));
        assert!(opts(&["--frobnicate".to_owned()]).is_err());
    }

    /// A snapshot written from power-on records its die (without the hash, the bench would refuse its own
    /// `--snapshot-out` as taken on another die); a run that reads or writes none hashes nothing.
    #[test]
    fn the_die_is_hashed_where_a_snapshot_is_read_or_written() {
        let o = |s: &str| opts(&s.split(' ').map(str::to_owned).collect::<Vec<_>>()).unwrap();
        assert!(!die_hash_wanted(&o("b --steps 4M"), false));
        assert!(die_hash_wanted(&o("b --steps 4M --snapshot-in s.snap"), true));
        assert!(die_hash_wanted(&o("b --steps 4M --snapshot-out s.snap"), false));
    }
}
