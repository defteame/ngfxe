// SPDX-License-Identifier: MPL-2.0

//! The bench's wasm module: `run`'s machine ([`crate::machine`]'s, built from the same options) stepped from JavaScript
//! in calls of a given size. `cargo xtask bench --wasm` builds it in `profile.wasm-machine` (the machine worker's)
//! through `wasm-bindgen --target web`, and `js/run.mjs` drives it and keeps the clocks.

use ngfxe_assembly::Assembled;
use ngfxe_emu_machine::RunStop;
use wasm_bindgen::prelude::{JsError, wasm_bindgen};

use crate::machine::{self, BenchRunner, Proxy};

#[cfg(feature = "dsp-lle")]
std::thread_local! {
    /// The maker of [`xlat_make`], in a worker that makes blocks.
    static XLAT_MAKER: std::cell::RefCell<Option<ngfxe_node_upp::lle::crates::xlat::XlatMaker>> =
        const { std::cell::RefCell::new(None) };
}

/// **LLE mode's blocks made on a second worker**, as in the web core's LLE module: this module, instantiated again in a
/// worker beside the machine's (`js/maker.mjs`), makes a block from a job the machine's executor hands over and returns
/// it.
#[cfg(feature = "dsp-lle")]
#[wasm_bindgen]
#[must_use]
pub fn xlat_make(job: &[u8]) -> Vec<u8> {
    XLAT_MAKER.with(|m| m.borrow_mut().get_or_insert_with(Default::default).make(job))
}

/// One class's machine, stepped by JavaScript.
#[wasm_bindgen]
pub struct Bench {
    a: Box<Assembled>,
    r: BenchRunner<()>,
    until: u64,
    stop: Option<String>,
    before: Proxy,
    /// The in-process A/B's other translator, aside while this one runs ([`Bench::xlat_xab`], [`Bench::xlat_swap`]).
    #[cfg(feature = "dsp-lle")]
    other: Option<ngfxe_node_upp::lle::DspXlat>,
    /// The node's quiet device phases (the knob QPHASES=off) with the translator aside: the switch goes with it at each
    /// turn of the in-process A/B.
    #[cfg(feature = "dsp-lle")]
    other_qphases: bool,
}

#[wasm_bindgen]
impl Bench {
    /// The machine `run` builds from `args` (its arguments, in its spelling: the build, `--steps`, `--net`,
    /// `--camera`, `--keys`, …) on `die`, from `snapshot` when given, with `scene` (the PPM's bytes) in front of the
    /// camera when `--camera` names a file.
    ///
    /// # Errors
    ///
    /// A bad option, no `--steps`, the machine's refusal — as a JavaScript error.
    #[wasm_bindgen(constructor)]
    pub fn new(
        die: &[u8],
        snapshot: Option<Vec<u8>>,
        scene: Option<Vec<u8>>,
        args: Vec<String>,
    ) -> Result<Bench, JsError> {
        let o = machine::opts(&args).map_err(|e| JsError::new(&e))?;
        let steps = o.steps.ok_or_else(|| JsError::new("run needs --steps"))?;
        let a = machine::build(die, &o, snapshot.as_deref(), scene.as_deref()).map_err(|e| JsError::new(&e))?;
        let until = a.machine.steps().saturating_add(steps);
        let before = Proxy::now(&a);
        Ok(Bench {
            a,
            r: BenchRunner::new(()),
            until,
            stop: None,
            before,
            #[cfg(feature = "dsp-lle")]
            other: None,
            #[cfg(feature = "dsp-lle")]
            other_qphases: true,
        })
    }

    /// Runs up to `steps` more steps, no further than `--steps` asked; the machine's step count after. A stop short
    /// of that (the machine's end, an audit finding) is kept: [`Bench::stop`].
    pub fn run(&mut self, steps: f64) -> f64 {
        let until = self.a.machine.steps().saturating_add(steps as u64).min(self.until);
        match self.a.machine.run(&mut self.r, until) {
            RunStop::Reached => {}
            RunStop::Audit(f) => self.stop = Some(format!("{f}")),
            other => self.stop = Some(format!("{other:?}")),
        }
        self.a.machine.steps() as f64
    }

    /// Whether the run is over: `--steps` reached, or a stop short of them.
    #[must_use]
    pub fn done(&self) -> bool {
        self.stop.is_some() || self.a.machine.steps() >= self.until
    }

    /// The machine's step count.
    #[must_use]
    pub fn steps(&self) -> f64 {
        self.a.machine.steps() as f64
    }

    /// Why the run stopped short, if it did.
    #[must_use]
    pub fn stop(&self) -> Option<String> {
        self.stop.clone()
    }

    /// The variants' counts, in `run`'s words.
    #[must_use]
    pub fn counts(&self) -> String {
        machine::counts(self.a.machine.stats(), self.r.lines)
    }

    /// The deterministic proxy of the run so far, `run`'s line: the native run's, count for count; in LLE mode the
    /// wait-loop skip's line after it (the worker compiles at once: compared).
    #[must_use]
    pub fn proxy(&self) -> String {
        let p = Proxy::now(&self.a).since(&self.before);
        match p.waitloop(true) {
            Some(w) => format!(
                "{}
{w}",
                p.line()
            ),
            None => p.line(),
        }
    }

    /// LLE mode's DSP translator's report (the browser executor's here): empty without one.
    #[must_use]
    pub fn xlat(&self) -> String {
        self.a
            .machine
            .nodes()
            .first()
            .and_then(ngfxe_assembly::AnyNode::upp)
            .and_then(ngfxe_node_upp::UppNode::dsp_xlat_report)
            .unwrap_or_default()
    }

    /// The MCU translator's lines (`run --mcu-xlat on` in the wasm module: the browser executor's blocks made on this
    /// thread, or on the makers beside it where the page started them): empty without one.
    #[must_use]
    pub fn mcu_xlat(&self) -> String {
        self.a
            .machine
            .nodes()
            .first()
            .and_then(ngfxe_assembly::AnyNode::upp)
            .and_then(ngfxe_node_upp::UppNode::mcu_xlat_report)
            .map(|r| {
                r + "
"
            })
            .unwrap_or_default()
    }

    /// Pauses (no run starts) or resumes the MCU translator, for the in-process A/B's turns (`node run.mjs --mcu-ab`).
    /// Whether there is one.
    pub fn mcu_xlat_pause(&mut self, paused: bool) -> bool {
        let Some(n) = self.a.machine.node_mut(0).upp_mut() else {
            return false;
        };
        if n.mcu_xlat_report().is_none() {
            return false;
        }
        n.set_mcu_xlat_paused(paused);
        true
    }

    /// The MCU translator offered a run only at a head, or at every plain step's top: the in-process A/B's turns
    /// (`node run.mjs --mcu-ab N --mcu-ab-heads`). Whether there is one.
    pub fn mcu_xlat_heads(&mut self, heads: bool) -> bool {
        let Some(n) = self.a.machine.node_mut(0).upp_mut() else {
            return false;
        };
        if n.mcu_xlat_report().is_none() {
            return false;
        }
        n.set_mcu_xlat_heads(heads);
        true
    }

    /// LLE mode's DSP translator's profile (`ngfxe_node_upp::UppNode::dsp_xlat_profile`, `XLP3`): empty without one.
    #[must_use]
    pub fn xlat_profile(&self) -> Vec<u8> {
        self.a
            .machine
            .nodes()
            .first()
            .and_then(ngfxe_assembly::AnyNode::upp)
            .and_then(ngfxe_node_upp::UppNode::dsp_xlat_profile)
            .unwrap_or_default()
    }

    /// Hands LLE mode's DSP translator an earlier run's profile for a warm start (`ngfxe_node_upp::UppNode::
    /// warm_dsp_xlat`: each of its blocks made at its first meeting): whether it was taken.
    pub fn xlat_warm(&mut self, profile: &[u8]) -> bool {
        self.a
            .machine
            .node_mut(0)
            .upp_mut()
            .is_some_and(|n| n.warm_dsp_xlat(profile))
    }

    /// **The translator under measurement knobs**, to measure a lever of the browser executor in one module: before the
    /// run, LLE mode's DSP translator is replaced by one over the browser executor as the node makes it, with options
    /// from `spec` (`NAME=VALUE,...`: `run --xlat native`'s knobs, named in `machine::native_xlat`; empty: the node's
    /// own). Whether one was set (none outside LLE mode).
    ///
    /// # Errors
    ///
    /// A spec naming no knob, or a value its knob does not take.
    #[cfg(feature = "dsp-lle")]
    pub fn xlat_knobs(&mut self, spec: &str) -> Result<bool, JsError> {
        let Some(x) = self.knobbed(spec)? else {
            return Ok(false);
        };
        let Some(n) = self.a.machine.node_mut(0).upp_mut() else {
            return Ok(false);
        };
        let _ = n.set_dsp_xlat(Some(x));
        // The node's quiet device phases, a knob of the spec's (QPHASES=off)
        n.set_quiet_phases(qphases(spec));
        Ok(true)
    }

    /// **The in-process A/B** (the native bench's `NGFXE_XAB_A`/`_B` in the browser executor, which cancels a loaded
    /// host's noise): translator A (`spec_a`, as [`Bench::xlat_knobs`] reads it) is set now and B (`spec_b`) made and
    /// held aside for [`Bench::xlat_swap`]; JavaScript runs them in turns over the same machine and times each turn.
    /// Whether both were made.
    ///
    /// # Errors
    ///
    /// A spec naming no knob, or a value its knob does not take.
    #[cfg(feature = "dsp-lle")]
    pub fn xlat_xab(&mut self, spec_a: &str, spec_b: &str) -> Result<bool, JsError> {
        let Some(b) = self.knobbed(spec_b)? else {
            return Ok(false);
        };
        self.other = Some(b);
        self.other_qphases = qphases(spec_b);
        self.xlat_knobs(spec_a)
    }

    /// The in-process A/B's turn ([`Bench::xlat_xab`]): swaps the translator held aside with the one that ran. Whether
    /// there was one.
    #[cfg(feature = "dsp-lle")]
    pub fn xlat_swap(&mut self) -> bool {
        let Some(x) = self.other.take() else {
            return false;
        };
        let Some(n) = self.a.machine.node_mut(0).upp_mut() else {
            return false;
        };
        self.other = n.set_dsp_xlat(Some(x));
        // the node's switch with its translator
        let q = n.quiet_phases_on();
        n.set_quiet_phases(self.other_qphases);
        self.other_qphases = q;
        true
    }

    /// A translator over the browser executor as the node makes it, its options set by `spec` (none outside LLE mode).
    #[cfg(feature = "dsp-lle")]
    fn knobbed(&mut self, spec: &str) -> Result<Option<ngfxe_node_upp::lle::DspXlat>, JsError> {
        machine::check_spec(spec, WASM_KNOBS).map_err(|e| JsError::new(&e))?;
        let knob = |name: &str| {
            spec.split(',')
                .filter_map(|kv| kv.split_once('='))
                .find(|(k, _)| k.trim() == name)
                .map(|(_, v)| v.trim().to_owned())
        };
        let options = exec_knobs(&knob).map_err(|e| JsError::new(&e))?;
        let Ok(host) = ngfxe_xlat_wasm::js::JsHost::new() else {
            return Ok(None);
        };
        let exec = ngfxe_xlat_wasm::exec::WasmExec::new(host, options);
        let Some(mut x) = self
            .a
            .machine
            .node_mut(0)
            .upp_mut()
            .and_then(|n| n.dsp_translator(exec))
        else {
            return Ok(None);
        };
        machine::knobs(&mut x, &knob).map_err(|e| JsError::new(&e))?;
        // the census of chain starts with the runs' causes in full, with the diagnostic ENDS
        if let Some(n) = self.a.machine.node_mut(0).upp_mut() {
            n.set_run_census(knob("ENDS").is_some());
        }
        Ok(Some(Box::new(x)))
    }

    /// The machine's D4SN snapshot now (`run --snapshot-out`'s): an end state to compare with the native run's.
    ///
    /// # Errors
    ///
    /// The machine's refusal to save, as a JavaScript error.
    pub fn snapshot(&mut self) -> Result<Vec<u8>, JsError> {
        let id = self.a.id;
        self.a.machine.snapshot(id).map_err(|e| JsError::new(&format!("{e:?}")))
    }
}

/// The knobs a spec of the wasm module may name: the translator's (`machine::knobs`), the browser executor's
/// ([`exec_knobs`]) and the node's `QPHASES`.
#[cfg(feature = "dsp-lle")]
const WASM_KNOBS: &[&str] = &[
    "HOT", "MAX", "SEG", "IO", "RESUME", "SIDES", "COLD", "MINSTART", "EDGE", "ENDS", "DYN", "SIDEF", "RELINK",
    "INCODE", "AWAY", "WARM", "DUMP", "BATCH", "GROUP", "FLUSH", "REGROUP", "RGEVERY", "RGSHARE", "RGROUNDS", "AHEAD",
    "QPHASES",
];

/// A spec's quiet device phases: on unless it says `QPHASES=off`.
#[cfg(feature = "dsp-lle")]
fn qphases(spec: &str) -> bool {
    !spec
        .split(',')
        .filter_map(|kv| kv.split_once('='))
        .any(|(k, v)| k.trim() == "QPHASES" && v.trim() == "off")
}

/// **The browser executor under measurement knobs** (beside the translator's, `machine::knobs`): its options from the
/// defaults, moved by `BATCH=N` (blocks a module), `GROUP=N` (a group function's bytes), `FLUSH=N` (a waiting block's
/// entries before its batch compiles), `AHEAD=N` (a warm start's makings in flight ahead of their first meeting;
/// `dispatcher`: the dispatcher's own); `REGROUP=N` (the hot blocks placed together again after N blocks entered by
/// the executor's run; 0 never), `RGEVERY=N` (a function of the placement every N entries; 0 all at once),
/// `RGSHARE=N` (the entries' share they hold, per mille), `RGROUNDS=N` (the placements).
///
/// # Errors
///
/// Each value a knob does not take, by its name and what it takes.
#[cfg(feature = "dsp-lle")]
fn exec_knobs(knob: &dyn Fn(&str) -> Option<String>) -> Result<ngfxe_xlat_wasm::exec::WasmOptions, String> {
    let mut o = ngfxe_xlat_wasm::exec::WasmOptions::default();
    let k = machine::Strict::new(knob);
    if let Some(n) = k.num::<u32>("BATCH") {
        o.batch = n.max(1);
    }
    if let Some(n) = k.num("GROUP") {
        o.group_bytes = n;
    }
    if let Some(n) = k.num("FLUSH") {
        o.flush_after = n;
    }
    // The hot blocks placed together again (REGROUP=N entries, RGEVERY=N entries, RGSHARE=per mille, RGROUNDS=N)
    if let Some(n) = k.num("REGROUP") {
        o.regroup_after = n;
    }
    if let Some(n) = k.num("RGEVERY") {
        o.regroup_every = n;
    }
    if let Some(n) = k.num("RGSHARE") {
        o.regroup_share = n;
    }
    if let Some(n) = k.num("RGROUNDS") {
        o.regroup_rounds = n;
    }
    match knob("AHEAD").as_deref() {
        Some("dispatcher") => o.warm_ahead = None,
        Some(v) => match v.parse::<u32>() {
            Ok(n) => o.warm_ahead = Some(n),
            Err(_) => k.refuse("AHEAD", v, "dispatcher|a number"),
        },
        None => {}
    }
    k.finish()?;
    Ok(o)
}

/// A phone of two nodes, stepped by JavaScript ([`crate::phone`]).
#[cfg(feature = "upp-omap1")]
#[wasm_bindgen]
pub struct Phone(crate::phone::Timed);

#[cfg(feature = "upp-omap1")]
#[wasm_bindgen]
impl Phone {
    /// The phone of the modem image `nor` and the engine's DiskOnChip `nand`, with the memory card `card` in its slot,
    /// `keys` queued.
    ///
    /// # Errors
    ///
    /// The session's refusal, or a key that is none, as a JavaScript error.
    #[wasm_bindgen(constructor)]
    pub fn new(nor: Vec<u8>, nand: Vec<u8>, keys: &str, card: Option<Vec<u8>>, rtc: &str) -> Result<Phone, JsError> {
        crate::phone::Timed::open(nor, nand, card, rtc, keys, None)
            .map(Phone)
            .map_err(|e| JsError::new(&e))
    }

    /// The translators warmed from an earlier session's profile, before the first step.
    ///
    /// # Errors
    ///
    /// One that is not of this phone's firmware.
    pub fn warm(&mut self, profile: &[u8]) -> Result<(), JsError> {
        self.0.warm(profile).map_err(|e| JsError::new(&e))
    }

    /// What the translators translated, for a later session; nothing without one.
    #[must_use]
    pub fn profile(&self) -> Option<Vec<u8>> {
        self.0.profile()
    }

    /// Turns on the engine's speed switches `names`, by commas, before its translators are made and the first step.
    ///
    /// # Errors
    ///
    /// A name that is none of the engine's.
    pub fn engine_on(&mut self, names: &str) -> Result<(), JsError> {
        self.0.engine_on(names).map_err(|e| JsError::new(&e))
    }

    /// How the engine's MPU runs: `on`, `off` or `check`, then by colons the meetings before a block is made and the
    /// makings away at the most while one of a profile's is made ahead.
    ///
    /// # Errors
    ///
    /// Another word, or no translator here.
    pub fn mpu_xlat(&mut self, mode: &str) -> Result<(), JsError> {
        self.0.mpu_xlat(mode).map_err(|e| JsError::new(&e))
    }

    /// How the engine's DSP runs: `on` or `off`.
    ///
    /// # Errors
    ///
    /// Another word, or no translator here.
    pub fn dsp_xlat(&mut self, mode: &str) -> Result<(), JsError> {
        self.0.dsp_xlat(mode).map_err(|e| JsError::new(&e))
    }

    /// What the DSP's translator did, nothing without one.
    #[must_use]
    pub fn dsp_xlat_report(&self) -> Option<String> {
        self.0.dsp_xlat_report()
    }

    /// What the engine's translator did, nothing without one.
    #[must_use]
    pub fn mpu_xlat_report(&self) -> Option<String> {
        self.0.mpu_xlat_report().map(|r| r.0)
    }

    /// Runs to the phone's millisecond `to`.
    ///
    /// # Errors
    ///
    /// The machine's stop short of it.
    pub fn run(&mut self, to: f64) -> Result<(), JsError> {
        self.0.run(to as u64 * crate::phone::MS).map_err(|e| JsError::new(&e))
    }

    /// Copies the whole machine as the rewind ring does; its bytes.
    ///
    /// # Errors
    ///
    /// The machine's refusal.
    pub fn copy(&mut self) -> Result<usize, JsError> {
        self.0.copy().map_err(|e| JsError::new(&e))
    }

    /// The last copy's sum.
    #[must_use]
    pub fn sum(&self) -> String {
        self.0.sum()
    }

    /// The counts since the last call, by tabs.
    pub fn counts(&mut self) -> String {
        self.0.counts()
    }

    /// The names of the counts, by tabs.
    #[must_use]
    pub fn columns() -> String {
        crate::phone::COLUMNS.join("\t")
    }

    /// Where both nodes stand.
    #[must_use]
    pub fn stands(&self) -> String {
        self.0.stands()
    }
}
