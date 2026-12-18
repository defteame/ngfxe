// SPDX-License-Identifier: MPL-2.0

//! The harness's module (wasm32): [`Harness`], a recorded world and the translator over the browser executor, for
//! `js/`'s drivers.
//!
//! - **Runs** in slices ([`Harness::start`], [`Harness::step`], [`Harness::finish`]): the interpreter alone
//!   (`interp`), the translator over the wasm executor (`xlat`, its cache kept from run to run until [`Harness::reset`]:
//!   the first run cold, the next warm), over the safe executor (`safe`); a page yields between slices, so a module
//!   compiled elsewhere ([`Harness::set_compiler`]) arrives while the replay runs. Each run's report is JSON.
//! - **The gate** ([`Harness::gate`]): `ngfxe-tests`' `xlat_lockstep` with the wasm executor — the interpreter's replay,
//!   then the translator's in lockstep with a shadow interpreter block by block and linked (every register, count and
//!   word written compared: the blocks lowered with their write log), coverage at least the floor, a snapshot mid-run
//!   byte-identical to the interpreter's and the run resumed from it ending identical.
//! - **The warm start** ([`Harness::warm`]): the last cache's profile made again by a fresh translator before a run,
//!   its blocks compiled in batches of a size given.

use js_sys::{Array, Function, Reflect, Uint8Array, WebAssembly};
use ngfxe_xlat::exec::Safe;
use ngfxe_xlat_c55x::dispatch::{DispatchOptions, Dispatcher};
use ngfxe_xlat_c55x::front::IoMode;
use ngfxe_xlat_c55x::{C55x, Ctx};
use ngfxe_xlat_testkit::replay::{COVERAGE_FLOOR, Replay, ReplayOptions, Report, Snap, World, replay};
use ngfxe_xlat_wasm::exec::{Host, REGROUP_AFTER, Submit, Waiting, WasmExec, WasmOptions};
use ngfxe_xlat_wasm::js::JsHost;
use ngfxe_xlat_wasm::lower::Lowering;
use wasm_bindgen::prelude::wasm_bindgen;
use wasm_bindgen::{JsCast, JsValue};

use crate::json;

/// The harness's host: the browser executor's [`JsHost`], and — when the page gives one — a compiler elsewhere (a
/// promise, a second worker): `submit(bytes, n) -> ticket`, `poll() -> null | [ticket, WebAssembly.Module]`.
struct HarnessHost {
    js: JsHost<C55x>,
    compiler: Option<(Function, Function)>,
    /// Tickets handed out and their modules' block counts.
    tickets: Vec<(u32, u32)>,
}

impl Host<C55x> for HarnessHost {
    fn instantiate(&mut self, module: &[u8], n: u32) -> Result<u32, &'static str> {
        self.js.instantiate(module, n)
    }

    fn submit(&mut self, module: Vec<u8>, n: u32) -> Submit {
        let Some((submit, _)) = &self.compiler else {
            return Submit::Done(self.js.instantiate(&module, n));
        };
        let bytes = Uint8Array::from(module.as_slice());
        match submit
            .call2(&JsValue::NULL, &bytes, &JsValue::from(n))
            .ok()
            .and_then(|t| t.as_f64())
        {
            Some(t) => {
                self.tickets.push((t as u32, n));
                Submit::Later(t as u32)
            }
            None => Submit::Done(Err("the page's compiler refused a module")),
        }
    }

    fn poll(&mut self) -> Option<(u32, Result<u32, &'static str>)> {
        let (_, poll) = self.compiler.as_ref()?;
        let got = poll.call0(&JsValue::NULL).ok()?;
        let pair: Array = got.dyn_into().ok()?;
        let ticket = pair.get(0).as_f64()? as u32;
        let i = self.tickets.iter().position(|t| t.0 == ticket)?;
        let (_, n) = self.tickets.swap_remove(i);
        let r = match pair.get(1).dyn_into::<WebAssembly::Module>() {
            Ok(m) => self
                .js
                .place(&m, n)
                .map_err(|_| "the engine did not instantiate a module compiled elsewhere"),
            Err(_) => Err("a module compiled elsewhere failed"),
        };
        Some((ticket, r))
    }

    fn call(&mut self, index: u32, entry: u32, ctx: &mut Ctx<'_>) -> i64 {
        self.js.call(index, entry, ctx)
    }

    fn now(&self) -> f64 {
        self.js.now()
    }
}

type Xl = Dispatcher<WasmExec<C55x, HarnessHost>>;

/// How the harness's translators are made.
#[derive(Clone, Copy, Debug, Default)]
struct Cfg {
    dispatch: DispatchOptions,
    exec: WasmOptions,
}

/// A run in progress.
enum Run {
    Interp(Replay, Box<Dispatcher<Safe>>),
    Safe(Replay),
    Xlat(Replay),
}

/// A recorded world and the translator over the browser executor.
#[wasm_bindgen]
pub struct Harness {
    world: World,
    cfg: Cfg,
    /// Boxed: wasm-bindgen's glue moves the harness by value, and the translator held inline makes those frames large.
    xl: Option<Box<Xl>>,
    safe: Option<Dispatcher<Safe>>,
    run: Option<(Run, &'static str)>,
    snap: Option<Snap>,
    compiler: Option<(Function, Function)>,
    clock: Clock,
}

/// `performance.now()` in seconds (0 without it).
pub(crate) struct Clock(Option<(JsValue, Function)>);

impl Clock {
    pub(crate) fn new() -> Clock {
        Clock(
            Reflect::get(&js_sys::global(), &"performance".into())
                .ok()
                .filter(JsValue::is_object)
                .and_then(|p| {
                    let f = Reflect::get(&p, &"now".into()).ok()?.dyn_into::<Function>().ok()?;
                    Some((p, f))
                }),
        )
    }

    pub(crate) fn secs(&self) -> f64 {
        self.0
            .as_ref()
            .and_then(|(p, f)| f.call0(p).ok())
            .and_then(|v| v.as_f64())
            .map_or(0.0, |ms| ms / 1000.0)
    }
}

/// `key=value` pairs separated by commas.
///
/// # Errors
///
/// A token that is not `key=value`.
fn pairs(spec: &str) -> Result<Vec<(&str, &str)>, String> {
    spec.split(',')
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(|t| {
            t.split_once('=')
                .map(|(k, v)| (k.trim(), v.trim()))
                .ok_or_else(|| format!("`{t}`: a setting is key=value"))
        })
        .collect()
}

#[wasm_bindgen]
impl Harness {
    /// A harness over the world `bytes` (`World::to_bytes`).
    ///
    /// # Errors
    /// Bytes that are not a world.
    #[wasm_bindgen(constructor)]
    pub fn new(bytes: &[u8]) -> Result<Harness, String> {
        let world = World::from_bytes(bytes).map_err(|e| format!("not a world: {}", e.0))?;
        Ok(Harness {
            world,
            cfg: Cfg::default(),
            xl: None,
            safe: None,
            run: None,
            snap: None,
            compiler: None,
            clock: Clock::new(),
        })
    }

    /// The world's label and steps.
    #[must_use]
    pub fn describe(&self) -> String {
        format!("{} ({} steps)", self.world.label, self.world.steps.len())
    }

    /// Sets how translators are made — `batch=N` (blocks a module), `group=BYTES` (its blocks grouped into functions of
    /// at most so many bytes; 0 a function a block), `flush=N` (a waiting block's entries before its batch compiles),
    /// `waiting=interp|safe`, `chain=0|1`, `incode=0|1` (links followed by the executor's run), `io=any|first|never`,
    /// `hot=N`, `bundles=N` (the longest block), `clean=0|1` (the IR's clean-up), `log=0|1`, `names=0|1` (the generated
    /// modules named, for a profiler), `infn=0|1` (links followed in a function's own code, a batch grouped by its
    /// links) — and drops the cache (the next run is cold).
    ///
    /// # Errors
    /// A key or value it does not know.
    pub fn configure(&mut self, spec: &str) -> Result<(), String> {
        let mut c = self.cfg;
        for (k, v) in pairs(spec)? {
            let num = || v.parse::<u32>().map_err(|_| format!("{k}={v}: not a number"));
            match k {
                "batch" => c.exec.batch = num()?.max(1),
                "flush" => c.exec.flush_after = num()?,
                "waiting" => {
                    c.exec.waiting = match v {
                        "interp" => Waiting::Interpret,
                        "safe" => Waiting::Safe,
                        _ => return Err(format!("waiting={v}: interp or safe")),
                    }
                }
                "chain" => c.dispatch.chain = num()? != 0,
                "io" => {
                    c.dispatch.front.io = match v {
                        "any" => IoMode::Any,
                        "first" => IoMode::FirstBundle,
                        "never" => IoMode::Never,
                        _ => return Err(format!("io={v}: any, first or never")),
                    }
                }
                "hot" => c.dispatch.hot = num()?.max(1),
                "bundles" => c.dispatch.front.max_bundles = num()?.max(1),
                "clean" => c.dispatch.front.clean = num()? != 0,
                "group" => c.exec.group_bytes = num()?,
                // the hot blocks placed together again after so many entries by the executor's run
                "regroup" => c.exec.regroup_after = u64::from(num()?),
                // … a function of them every so many entries (0: all at once)
                "rgevery" => c.exec.regroup_every = u64::from(num()?),
                "rgshare" => c.exec.regroup_share = num()?,
                "rgrounds" => c.exec.regroup_rounds = num()?,
                // the generated modules named (a profiler's names for them)
                "names" => c.exec.names = num()? != 0,
                // links followed in a function's own code, a batch grouped by its links
                "infn" => c.exec.in_function = num()? != 0,
                "log" => {
                    c.exec.lowering = Lowering {
                        log_writes: num()? != 0,
                        ..c.exec.lowering
                    }
                }
                // the links between blocks followed by the executor's run
                "incode" => {
                    c.exec.lowering = Lowering {
                        chain: num()? != 0,
                        ..c.exec.lowering
                    }
                }
                _ => return Err(format!("{k}: not an option")),
            }
        }
        self.cfg = c;
        self.reset();
        Ok(())
    }

    /// Gives the executor a compiler elsewhere (`submit(bytes, n) -> ticket`, `poll() -> null | [ticket, Module]`),
    /// or takes it away (both null); drops the cache.
    pub fn set_compiler(&mut self, submit: JsValue, poll: JsValue) {
        self.compiler = match (submit.dyn_into::<Function>(), poll.dyn_into::<Function>()) {
            (Ok(s), Ok(p)) => Some((s, p)),
            _ => None,
        };
        self.reset();
    }

    /// Drops the translators' caches: the next translated run is cold.
    pub fn reset(&mut self) {
        self.xl = None;
        self.safe = None;
    }

    fn xl(&mut self) -> Result<&mut Xl, String> {
        if self.xl.is_none() {
            let js = JsHost::<C55x>::new().map_err(|e| format!("no browser executor here: {e:?}"))?;
            let host = HarnessHost {
                js,
                compiler: self.compiler.clone(),
                tickets: Vec::new(),
            };
            self.xl = Some(Box::new(Dispatcher::new(
                WasmExec::new(host, self.cfg.exec),
                self.cfg.dispatch,
            )));
        }
        self.xl.as_deref_mut().ok_or_else(|| String::from("no translator"))
    }

    /// Starts a run: `interp`, `xlat` or `safe`; `spec`: `lockstep=1`, `snap=STEP` (a snapshot at that step, kept for
    /// [`Harness::start`]'s `from=snap`), `from=snap`.
    ///
    /// # Errors
    /// A mode or option it does not know; no snapshot to start from.
    pub fn start(&mut self, mode: &str, spec: &str) -> Result<(), String> {
        let mut o = ReplayOptions {
            translate: mode != "interp",
            dispatch: self.cfg.dispatch,
            ..ReplayOptions::default()
        };
        let mut from = false;
        for (k, v) in pairs(spec)? {
            match k {
                "lockstep" => o.lockstep = v == "1",
                "snap" => o.snap_at = v.parse().map_err(|_| format!("snap={v}: not a step"))?,
                "from" => from = v == "snap",
                _ => return Err(format!("{k}: not an option")),
            }
        }
        let snap = if from {
            Some(self.snap.as_ref().ok_or("no snapshot taken yet")?)
        } else {
            None
        };
        let r = Replay::new(&self.world, snap, o);
        let run = match mode {
            "interp" => Run::Interp(r, Box::new(Dispatcher::new(Safe::new(), o.dispatch))),
            "safe" => {
                if self.safe.is_none() {
                    self.safe = Some(Dispatcher::new(Safe::new(), self.cfg.dispatch));
                }
                Run::Safe(r)
            }
            "xlat" => {
                let xl = self.xl()?;
                xl.stats = ngfxe_xlat_c55x::dispatch::Stats::default();
                xl.exec.stats = ngfxe_xlat_wasm::exec::Stats::default();
                Run::Xlat(r)
            }
            _ => return Err(format!("{mode}: interp, xlat or safe")),
        };
        self.run = Some((
            run,
            match mode {
                "interp" => "interp",
                "safe" => "safe",
                _ => "xlat",
            },
        ));
        Ok(())
    }

    /// Runs the run on for `steps` steps: whether it has ended.
    pub fn step(&mut self, steps: u32) -> bool {
        let clock = &self.clock;
        let now = || clock.secs();
        let w = &self.world;
        match &mut self.run {
            Some((Run::Interp(r, t), _)) => r.run(w, t, steps as usize, &now),
            Some((Run::Safe(r), _)) => match self.safe.as_mut() {
                Some(t) => r.run(w, t, steps as usize, &now),
                None => true,
            },
            Some((Run::Xlat(r), _)) => match self.xl.as_deref_mut() {
                Some(t) => {
                    let done = r.run(w, t, steps as usize, &now);
                    // a slice's end: whatever waits for a module is compiled now (the page yields next)
                    t.exec.poll();
                    done
                }
                None => true,
            },
            None => true,
        }
    }

    /// Where the run stands: the step, and the world's steps.
    #[must_use]
    pub fn at(&self) -> Vec<u32> {
        match &self.run {
            Some((Run::Interp(r, _) | Run::Safe(r) | Run::Xlat(r), _)) => {
                let (k, n) = r.at();
                vec![k as u32, n as u32]
            }
            None => vec![0, self.world.steps.len() as u32],
        }
    }

    /// Ends the run: its report as JSON (a snapshot it took kept).
    pub fn finish(&mut self) -> String {
        let Some((run, mode)) = self.run.take() else {
            return String::from("{}");
        };
        let rep = match run {
            Run::Interp(r, t) => r.finish(&t),
            Run::Safe(r) => match self.safe.as_ref() {
                Some(t) => r.finish(t),
                None => Report::default(),
            },
            Run::Xlat(r) => match self.xl.as_deref() {
                Some(t) => r.finish(t),
                None => Report::default(),
            },
        };
        if let Some(s) = &rep.snap {
            self.snap = Some(s.clone());
        }
        let exec = (mode == "xlat")
            .then(|| self.xl.as_deref().map(|x| x.exec.stats.clone()))
            .flatten();
        json::report_json(mode, &rep, exec.as_ref())
    }

    /// A whole run at once (`start`, `step` to the end, `finish`).
    ///
    /// # Errors
    /// As [`Harness::start`].
    pub fn run(&mut self, mode: &str, spec: &str) -> Result<String, String> {
        self.start(mode, spec)?;
        while !self.step(u32::MAX) {}
        Ok(self.finish())
    }

    /// **The gate** over this world: its findings as JSON — `ok`, the lines, the first failure.
    pub fn gate(&mut self) -> String {
        let t0 = self.clock.secs();
        let mut lines: Vec<String> = Vec::new();
        let r = self.gate_checks(&mut lines);
        json::gate_result(&self.world.label, self.clock.secs() - t0, &lines, &r)
    }

    /// The gate's checks, as `xlat_lockstep`'s `one_world` with the wasm executor.
    fn gate_checks(&mut self, lines: &mut Vec<String>) -> Result<(), String> {
        let clock = &self.clock;
        let now = || clock.secs();
        let w = &self.world;
        let interp = ReplayOptions {
            translate: false,
            ..ReplayOptions::default()
        };
        let ri = replay(
            w,
            None,
            &mut Dispatcher::new(Safe::new(), interp.dispatch),
            interp,
            &now,
        );
        gate_eq(
            "the interpreter's run: steps whose bundle is not the recording's",
            ri.diverged,
            0,
        )?;
        lines.push(format!(
            "the interpreter: {} instructions in {:.2} s ({:.1} ns an instruction)",
            ri.instructions,
            ri.seconds,
            ri.seconds * 1e9 / ri.instructions.max(1) as f64
        ));
        // the block entries of the run block by block
        let mut entries = 0;
        for chain in [false, true] {
            let o = ReplayOptions {
                lockstep: true,
                dispatch: DispatchOptions {
                    chain,
                    ..self.cfg.dispatch
                },
                ..ReplayOptions::default()
            };
            let mut exec = self.gate_exec(true);
            // a recording is too short for the hot blocks' placement as the page sets it: in the linked run, unless the
            // configuration says otherwise, it starts after an eighth of the entries and goes in over the next ones
            let placed = chain && exec.regroup_after == REGROUP_AFTER;
            if placed {
                exec.regroup_after = entries / 8;
                exec.regroup_every = entries / 200;
            }
            let mut xl = Dispatcher::new(WasmExec::new(gate_host()?, exec), o.dispatch);
            let r = replay(w, None, &mut xl, o, &now);
            let what = if chain { "linked" } else { "block by block" };
            if r.mismatches != 0 {
                return Err(format!(
                    "{what}: {} lockstep mismatches: {}",
                    r.mismatches,
                    r.first_mismatch.join(" | ")
                ));
            }
            for (check, got, want) in r.against(&ri) {
                gate_eq(&format!("{what}: {check}"), got, want)?;
            }
            // a module the engine refuses leaves its blocks to the safe stand-ins -- exact, so only this count shows
            // a lowering the engine does not validate
            gate_eq(
                &format!("{what}: generated modules the engine refused"),
                xl.exec.stats.failed,
                0,
            )?;
            if r.coverage() < COVERAGE_FLOOR {
                return Err(format!(
                    "{what}: coverage {:.2} % below {:.0} %",
                    100.0 * r.coverage(),
                    100.0 * COVERAGE_FLOOR
                ));
            }
            let d = &r.dispatch;
            let e = &xl.exec.stats;
            entries = d.entries;
            if placed && (e.regroup_functions == 0 || xl.exec.to_place() != 0) {
                return Err(format!(
                    "{what}: the hot blocks placed again into {} function(s), {} still to go in at the end",
                    e.regroup_functions,
                    xl.exec.to_place()
                ));
            }
            lines.push(format!(
                "{what}, in lockstep: 0 mismatches, {:.2} % of {} instructions translated, {} block entries ({} linked), \
                 exits [variant, end, side] {:?}, {} blocks in {} modules ({} bytes of wasm)",
                100.0 * r.coverage(),
                r.instructions,
                d.entries,
                d.linked,
                d.exits,
                e.blocks,
                e.modules,
                e.bytes
            ));
            // the hot blocks placed together again, when they were
            if e.regroups != 0 {
                lines.push(format!(
                    "{what}: the hot blocks placed together again {} time(s), {} block(s) into {} function(s), {} more \
                     still to go in",
                    e.regroups,
                    e.regrouped,
                    e.regroup_functions,
                    xl.exec.to_place()
                ));
            }
        }
        self.gate_snapshot(&ri, lines)
    }

    /// The executor's options in the gate: the page's, its blocks lowered with their write log when `log`.
    fn gate_exec(&self, log: bool) -> WasmOptions {
        WasmOptions {
            lowering: Lowering {
                log_writes: log,
                ..self.cfg.exec.lowering
            },
            ..self.cfg.exec
        }
    }

    /// The gate's snapshot (`xlat_lockstep`'s `snapshots`, a separate function so the gate's frame stays under clippy's
    /// stack-size threshold): a snapshot mid-run, translated and interpreted, at the same step; the rest resumed from
    /// the translated one, ending at the interpreter's `ri`.
    fn gate_snapshot(&self, ri: &Report, lines: &mut Vec<String>) -> Result<(), String> {
        let clock = &self.clock;
        let now = || clock.secs();
        let w = &self.world;
        let half = (w.steps.len() / 2) as u32;
        let ox = ReplayOptions {
            snap_at: half,
            dispatch: self.cfg.dispatch,
            ..ReplayOptions::default()
        };
        let mut xl = Dispatcher::new(WasmExec::new(gate_host()?, self.gate_exec(false)), ox.dispatch);
        let rx = replay(w, None, &mut xl, ox, &now);
        gate_eq("translated: the lead3 section at the end", rx.lead3, ri.lead3)?;
        gate_eq("translated: the memory at the end", rx.mem, ri.mem)?;
        gate_eq(
            "translated: generated modules the engine refused",
            xl.exec.stats.failed,
            0,
        )?;
        let sx = rx.snap.ok_or("no snapshot taken")?;
        let oi = ReplayOptions {
            translate: false,
            snap_at: sx.k as u32,
            ..ReplayOptions::default()
        };
        let ri2 = replay(w, None, &mut Dispatcher::new(Safe::new(), oi.dispatch), oi, &now);
        let si = ri2.snap.ok_or("no interpreter snapshot")?;
        for (check, holds) in sx.against(&si) {
            if !holds {
                return Err(format!("{check}: does not hold"));
            }
        }
        let o = ReplayOptions {
            dispatch: self.cfg.dispatch,
            ..ReplayOptions::default()
        };
        let mut xl = Dispatcher::new(WasmExec::new(gate_host()?, self.gate_exec(false)), o.dispatch);
        let rr = replay(w, Some(&sx), &mut xl, o, &now);
        gate_eq("resumed translated: the lead3 section at the end", rr.lead3, ri.lead3)?;
        gate_eq("resumed translated: the memory at the end", rr.mem, ri.mem)?;
        gate_eq(
            "resumed translated: generated modules the engine refused",
            xl.exec.stats.failed,
            0,
        )?;
        lines.push(format!(
            "a snapshot at step {} byte-identical to the interpreter's ({} + {} bytes), the run resumed from it identical",
            sx.k,
            sx.lead3.len(),
            sx.mem.len()
        ));
        Ok(())
    }

    /// **The warm start**: the current cache's profile made again by a fresh translator — its blocks compiled in
    /// modules of `batch` — before a run; the time it took and the counts, as JSON. The cache is then that translator's.
    ///
    /// # Errors
    /// No cache to take a profile from.
    pub fn warm(&mut self, batch: u32) -> Result<String, String> {
        let profile = self
            .xl
            .as_deref()
            .ok_or("no translated run yet: no profile")?
            .cache
            .profile()
            .to_vec();
        let mut c = self.cfg;
        c.exec.batch = batch.max(1);
        let js = JsHost::<C55x>::new().map_err(|e| format!("no browser executor here: {e:?}"))?;
        let host = HarnessHost {
            js,
            compiler: None,
            tickets: Vec::new(),
        };
        let mut xl = Dispatcher::new(WasmExec::new(host, c.exec), self.cfg.dispatch);
        let mut r = Replay::new(&self.world, None, ReplayOptions::default());
        let t0 = self.clock.secs();
        let made = r.warm(&mut xl, &profile);
        xl.exec.flush();
        let t = self.clock.secs() - t0;
        let e = xl.exec.stats.clone();
        // the warm translator keeps the run's batch size from here
        xl.exec.opts.batch = self.cfg.exec.batch;
        self.xl = Some(Box::new(xl));
        Ok(format!(
            "{{\"profile\":{},\"made\":{made},\"s\":{t:.6},\"modules\":{},\"bytes\":{},\"lower_s\":{:.6},\
             \"compile_s\":{:.6},\"largest\":{}}}",
            profile.len(),
            e.modules,
            e.bytes,
            e.lower_s,
            e.compile_s,
            e.largest
        ))
    }
}

/// The gate's browser executor's host (no compiler elsewhere).
fn gate_host() -> Result<HarnessHost, String> {
    Ok(HarnessHost {
        js: JsHost::<C55x>::new().map_err(|e| format!("no browser executor here: {e:?}"))?,
        compiler: None,
        tickets: Vec::new(),
    })
}

/// A gate's check that `a` is `b`.
fn gate_eq(what: &str, a: u64, b: u64) -> Result<(), String> {
    if a == b {
        Ok(())
    } else {
        Err(format!("{what}: {a} against {b}"))
    }
}
