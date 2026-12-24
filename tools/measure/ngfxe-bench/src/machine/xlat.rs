// SPDX-License-Identifier: MPL-2.0

//! The translator's measurement lab: the translator `--xlat` names (the machine's own, none, the safe executor, or the
//! desktop executor compiling at once, on a schedule, through the wire or on held threads) set in the machine's node,
//! where its compiler threads are placed, and the measurement knobs (`NGFXE_XLAT_<NAME>`, a `NAME=VALUE,…` set) that
//! shape a translator.

use super::{Opts, Xlat};

/// The translator `o.xlat` names set in node `n` (a separate function, which keeps the executors' values off
/// [`super::build`]'s frame, under clippy's stack-size threshold).
///
/// # Errors
///
/// A translator this build or this machine does not have.
pub(super) fn set_xlat(n: &mut ngfxe_node_upp::UppNode, o: &Opts) -> Result<(), String> {
    match o.xlat {
        Xlat::Machine => {}
        Xlat::Off => {
            let _ = n.set_dsp_xlat(None);
        }
        // the translator's node half is LLE mode's (natively always; in the wasm module with `dsp-lle`)
        #[cfg(any(not(target_arch = "wasm32"), feature = "dsp-lle"))]
        Xlat::Safe => {
            // natively under the knobs too (the block code's levers counted, the `ops` feature)
            #[cfg(not(target_arch = "wasm32"))]
            {
                let x = boxed(n, ngfxe_xlat::exec::Safe::new(), &env_knob, false)?;
                let _ = n.set_dsp_xlat(Some(x));
            }
            #[cfg(target_arch = "wasm32")]
            if !n.use_dsp_executor(ngfxe_xlat::exec::Safe::new()) {
                return Err(String::from(
                    "--xlat safe: no translator for this machine (LLE mode only)",
                ));
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        Xlat::Native => {
            // NGFXE_XLAT_TIME=1: the translator's calls and the executor's runs timed (`xtime`)
            let timed = ngfxe_host::roots::flag("NGFXE_XLAT_TIME");
            let x = native_xlat(n, &env_knob, timed, o.place.clone())?;
            let _ = n.set_dsp_xlat(Some(x));
            // the census of chain starts with the runs' causes in full, with the diagnostic ENDS
            n.set_run_census(env_knob("ENDS").is_some());
        }
        #[cfg(not(target_arch = "wasm32"))]
        Xlat::Sched(sched) => {
            let e = ngfxe_xlat_native::Native::new(ngfxe_xlat_native::NativeOptions::default())?;
            let x = boxed(n, ngfxe_xlat_testkit::sched::Scheduled::new(e, sched), &env_knob, false)?;
            let _ = n.set_dsp_xlat(Some(x));
        }
        #[cfg(not(target_arch = "wasm32"))]
        Xlat::Wire(sched) | Xlat::Wire1(sched) => {
            let e = ngfxe_xlat_native::Native::new(ngfxe_xlat_native::NativeOptions::default())?;
            let maker = ngfxe_xlat_c55x::wire::Maker::<ngfxe_node_upp::fabric::Fab>::new();
            let s = ngfxe_xlat_testkit::sched::Scheduled::new(e, sched).through_wire(Box::new(maker));
            let s = if matches!(o.xlat, Xlat::Wire1(_)) {
                s.one_round()
            } else {
                s
            };
            let x = boxed(n, s, &env_knob, false)?;
            let _ = n.set_dsp_xlat(Some(x));
        }
        #[cfg(not(target_arch = "wasm32"))]
        Xlat::Thread(us, seed) => {
            crate::run::hold_compiles(us, seed);
            let place = o.place.clone().unwrap_or_else(placement);
            let e = ngfxe_xlat_native::Native::background(
                ngfxe_xlat_native::NativeOptions::default(),
                Some(crate::run::held_clock),
                &|f| placed(&place, f),
            )?;
            let x = boxed(n, e, &env_knob, false)?;
            let _ = n.set_dsp_xlat(Some(x));
        }
        #[cfg(all(target_arch = "wasm32", not(feature = "dsp-lle")))]
        Xlat::Safe => return Err(String::from("--xlat safe: a module without LLE mode")),
        #[cfg(target_arch = "wasm32")]
        Xlat::Native | Xlat::Sched(_) | Xlat::Wire(_) | Xlat::Wire1(_) | Xlat::Thread(..) => {
            return Err(String::from(
                "--xlat native, sched, thread: the desktop executor, native only",
            ));
        }
    }
    Ok(())
}

/// **The placement the bench's machine runs under** (the frontends' `ngfxe_host::placement`): `NGFXE_PLACEMENT` when it
/// names a policy (the measurement's knob: `off`, `apart` and its variants), else the frontends' default.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn placement() -> ngfxe_host::placement::Placement {
    let policy = ngfxe_host::placement::Policy::from_env()
        .ok()
        .flatten()
        .unwrap_or_default();
    ngfxe_host::placement::Placement::new(policy)
}

/// A compiler thread started as the frontends start one: the asking thread (the bench's, which builds and runs the
/// machine) placed as the machine's, the new one placed first thing; with the policy's `show`, what was done on
/// stderr.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn placed(place: &ngfxe_host::placement::Placement, job: Box<dyn FnOnce() + Send>) {
    place.machine();
    if place.policy().show {
        eprintln!("placement {}", place.said());
    }
    let p = place.clone();
    std::thread::spawn(move || {
        p.compiler();
        job();
    });
}

/// A thread that runs a part of the machine beside it, started as the frontends start one ([`placed`]).
#[cfg(all(feature = "tiku", not(target_arch = "wasm32")))]
pub(super) fn beside(place: &ngfxe_host::placement::Placement, job: Box<dyn FnOnce() + Send>) {
    place.machine();
    let p = place.clone();
    std::thread::spawn(move || {
        p.beside();
        job();
    });
}

/// A measurement knob from the environment on any target: `NGFXE_XLAT_<name>` natively, none in wasm (the module's knobs
/// come from JavaScript: `Bench::xlat_knobs`).
pub(crate) fn env_knob_any(name: &str) -> Option<String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        env_knob(name)
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = name;
        None
    }
}

/// A measurement knob from the environment: `NGFXE_XLAT_<name>`.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn env_knob(name: &str) -> Option<String> {
    std::env::var(format!("NGFXE_XLAT_{name}")).ok()
}

/// **A knob set** (the in-process A/B's, `NGFXE_XAB_A`/`_B`): `NAME=VALUE,...` over the environment's knobs.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn knob_set(spec: &str) -> impl Fn(&str) -> Option<String> + '_ {
    move |name: &str| {
        spec.split(',')
            .filter_map(|kv| kv.split_once('='))
            .find(|(k, _)| k.trim() == name)
            .map(|(_, v)| v.trim().to_owned())
            .or_else(|| env_knob(name))
    }
}

/// The knobs a spec of the native bench may name: the desktop executor's ([`native_xlat`]), the translator's
/// ([`knobs`]) and the node's `QPHASES`.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) const NATIVE_KNOBS: &[&str] = &[
    "OPT", "REGALLOC", "REGS", "CHAIN", "THREADS", "BG", "ARENA", "HUGE", "HOT", "MAX", "SEG", "IO", "RESUME", "SIDES",
    "COLD", "MINSTART", "EDGE", "ENDS", "DYN", "SIDEF", "RELINK", "INCODE", "AWAY", "WARM", "DUMP", "QPHASES",
];

/// A spec's tokens checked: each one `NAME=VALUE`, each name one of `names`, `QPHASES` on or off.
///
/// # Errors
///
/// The first token that is not, and what the spec may name.
#[cfg(any(not(target_arch = "wasm32"), feature = "dsp-lle"))]
pub(crate) fn check_spec(spec: &str, names: &[&str]) -> Result<(), String> {
    for token in spec.split(',').map(str::trim).filter(|t| !t.is_empty()) {
        let Some((k, v)) = token.split_once('=') else {
            return Err(format!("`{token}`: a knob is NAME=VALUE"));
        };
        let (k, v) = (k.trim(), v.trim());
        if !names.contains(&k) {
            return Err(format!("`{k}`: no knob of this name ({})", names.join(", ")));
        }
        if k == "QPHASES" && !matches!(v, "on" | "off") {
            return Err(format!("QPHASES={v}: QPHASES takes on|off"));
        }
    }
    Ok(())
}

/// Knobs read strictly: a value a knob does not take is kept as an error naming the knob and what it takes.
#[cfg(any(not(target_arch = "wasm32"), feature = "dsp-lle"))]
pub(crate) struct Strict<'a> {
    knob: &'a dyn Fn(&str) -> Option<String>,
    errors: core::cell::RefCell<Vec<String>>,
}

#[cfg(any(not(target_arch = "wasm32"), feature = "dsp-lle"))]
impl<'a> Strict<'a> {
    pub(crate) fn new(knob: &'a dyn Fn(&str) -> Option<String>) -> Self {
        Strict {
            knob,
            errors: core::cell::RefCell::new(Vec::new()),
        }
    }

    /// A number knob's value.
    pub(crate) fn num<T: core::str::FromStr>(&self, name: &str) -> Option<T> {
        let v = (self.knob)(name)?;
        let n = v.parse().ok();
        if n.is_none() {
            self.refuse(name, &v, "a number");
        }
        n
    }

    /// A word knob's value, one of `words`.
    pub(crate) fn word(&self, name: &str, words: &[&'static str]) -> Option<&'static str> {
        let v = (self.knob)(name)?;
        let w = words.iter().copied().find(|w| *w == v);
        if w.is_none() {
            self.refuse(name, &v, &words.join("|"));
        }
        w
    }

    /// Whether a switch knob (any value) is set.
    pub(crate) fn set(&self, name: &str) -> bool {
        (self.knob)(name).is_some()
    }

    /// Keeps `name=v` as an error: the knob takes `takes`.
    pub(crate) fn refuse(&self, name: &str, v: &str, takes: &str) {
        self.errors
            .borrow_mut()
            .push(format!("{name}={v}: {name} takes {takes}"));
    }

    /// The errors, if any were kept.
    ///
    /// # Errors
    ///
    /// Each value a knob did not take.
    pub(crate) fn finish(self) -> Result<(), String> {
        let errors = self.errors.into_inner();
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors.join("; "))
        }
    }
}

/// **Agent 1's translator over the desktop executor**, its knobs from `knob` (the measurement's levers that stay; the
/// translator's own knobs are [`knobs`]'): the executor's OPT (Cranelift's level: `none`, `size`), REGALLOC=single
/// (Cranelift's single-pass allocator), REGS=vars (the fields a block caches in variables), CHAIN=off (no links
/// followed between blocks), THREADS=N (compiler threads), BG (compiled on their own threads, placed by `place`,
/// else [`placement`]'s); ARENA=packed|on|sealed|off (the code arena), HUGE=on|off (its huge pages). Its calls timed
/// when `timed` (`xtime`).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn native_xlat(
    n: &mut ngfxe_node_upp::UppNode,
    knob: &dyn Fn(&str) -> Option<String>,
    timed: bool,
    place: Option<ngfxe_host::placement::Placement>,
) -> Result<ngfxe_node_upp::lle::DspXlat, String> {
    let k = Strict::new(knob);
    let opt = match k.word("OPT", &["none", "size", "speed"]) {
        Some("none") => "none",
        Some("size") => "speed_and_size",
        _ => "speed",
    };
    let nopts = ngfxe_xlat_native::NativeOptions {
        opt_level: opt,
        regalloc: if k.word("REGALLOC", &["single", "backtracking"]) == Some("single") {
            "single_pass"
        } else {
            "backtracking"
        },
        fields_in_memory: k.word("REGS", &["vars", "memory"]) != Some("vars"),
        chain: k.word("CHAIN", &["on", "off"]) != Some("off"),
        // the executor's own count unless the knob names one (`--xlat native` as the machine's)
        threads: k
            .num::<u8>("THREADS")
            .map_or_else(ngfxe_xlat_native::default_threads, |n| n.clamp(1, 16)),
        arena: match k.word("ARENA", &["packed", "on", "sealed", "off"]) {
            Some("on" | "packed") => ngfxe_xlat_native::CodeArena::Packed,
            Some("sealed") => ngfxe_xlat_native::CodeArena::Sealed,
            Some(_) => ngfxe_xlat_native::CodeArena::Off,
            None => ngfxe_xlat_native::NativeOptions::default().arena,
        },
        huge: k
            .word("HUGE", &["on", "off"])
            .map_or(ngfxe_xlat_native::NativeOptions::default().huge, |v| v == "on"),
        ..ngfxe_xlat_native::NativeOptions::default()
    };
    let bg = k.set("BG");
    k.finish()?;
    let e = if bg {
        let place = place.unwrap_or_else(placement);
        ngfxe_xlat_native::Native::background(nopts, Some(ngfxe_testkit::cpu::since_start), &|f| placed(&place, f))?
    } else {
        let mut e = ngfxe_xlat_native::Native::new(nopts)?;
        e.set_clock(ngfxe_testkit::cpu::since_start);
        e
    };
    if timed {
        boxed(n, crate::xtime::TimedExec::new(e), knob, true)
    } else {
        boxed(n, e, knob, false)
    }
}

/// Agent 1's translator over `exec`, its knobs set ([`knobs`]), its calls timed when `timed` (`xtime`).
#[cfg(not(target_arch = "wasm32"))]
fn boxed<E>(
    n: &ngfxe_node_upp::UppNode,
    exec: E,
    knob: &dyn Fn(&str) -> Option<String>,
    timed: bool,
) -> Result<ngfxe_node_upp::lle::DspXlat, String>
where
    E: ngfxe_xlat::exec::Executor<ngfxe_xlat_c55x::C55x> + Send + 'static,
    E::Code: Send,
{
    let mut x = Box::new(
        n.dsp_translator(exec)
            .ok_or("--xlat native: no translator for this machine (LLE mode only)")?,
    );
    knobs(&mut x, knob)?;
    Ok(if timed {
        Box::new(crate::xtime::TimedBlocks::new(x))
    } else {
        x
    })
}

/// `run --xlat native`'s measurement knobs over translator `x` (and the wasm module's, `Bench::xlat_knobs`): HOT=N
/// (the hot count), MAX=N (the longest block), SEG=N (the budget's segments), IO=first|never|any (where a
/// block may reach the I/O space), RESUME=off (no resume points), SIDES (a side exit a guard, counted: a diagnostic),
/// COLD=off (no cold filter), EDGE=all (every block after one that reaches the I/O space held to the step's edge), ENDS
/// (the chains' ends counted: a diagnostic), DYN=off (no link checked at run time), INCODE=off (no link set in the
/// blocks' code), AWAY=off (blocks made on the machine's thread), WARM=N (a warm start's makings in flight ahead),
/// DUMP=N (the N hottest blocks with their IR in the report); MINSTART=N (no chain begun with fewer cycles left);
/// SIDEF=off (no side exit followed) and RELINK=off (a link into a closed resume point ends its chain).
///
/// # Errors
///
/// Each value a knob does not take, by its name and what it takes.
#[cfg(any(not(target_arch = "wasm32"), feature = "dsp-lle"))]
pub(crate) fn knobs<E: ngfxe_xlat::exec::Executor<ngfxe_xlat_c55x::C55x>>(
    x: &mut ngfxe_xlat_c55x::dispatch::Dispatcher<E>,
    knob: &dyn Fn(&str) -> Option<String>,
) -> Result<(), String> {
    let k = Strict::new(knob);
    let off = |name: &str| k.word(name, &["on", "off"]) == Some("off");
    if let Some(h) = k.num("HOT") {
        x.opts.hot = h;
    }
    if let Some(m) = k.num("MAX") {
        x.opts.front.max_bundles = m;
    }
    if let Some(s) = k.num("SEG") {
        x.opts.front.segment = s;
    }
    match k.word("IO", &["first", "never", "any"]) {
        Some("first") => x.opts.front.io = ngfxe_xlat_c55x::front::IoMode::FirstBundle,
        Some("never") => x.opts.front.io = ngfxe_xlat_c55x::front::IoMode::Never,
        _ => {}
    }
    if off("RESUME") {
        x.opts.front.resumes = false;
    }
    if k.set("SIDES") {
        x.opts.front.split_guards = true;
        x.opts.diag_sides = true;
    }
    if off("COLD") {
        x.opts.cold = false;
    }
    // No chain begun with fewer than N cycles left in the run (MINSTART=N; 0 every offer looked at)
    if let Some(n) = k.num("MINSTART") {
        x.opts.min_start = n;
    }
    if k.word("EDGE", &["all", "first"]) == Some("all") {
        x.opts.edge_first = false;
    }
    if k.set("ENDS") {
        x.opts.diag_ends = true;
    }
    if off("DYN") {
        x.opts.dynamic_links = false;
    }
    // A side exit followed (SIDEF=off: the chain ends there); a link into a closed resume point looked up again
    // (RELINK=off: the chain ends there)
    if off("SIDEF") {
        x.opts.follow_sides = false;
    }
    if off("RELINK") {
        x.opts.relink_closed = false;
    }
    if off("INCODE") {
        x.opts.links_in_code = false;
    }
    if off("AWAY") {
        x.opts.away = false;
    }
    if let Some(n) = k.num("WARM") {
        x.opts.warm_ahead = n;
    }
    if let Some(n) = k.num("DUMP") {
        x.opts.dump_hot = n;
        x.opts.keep_ir = true;
    }
    k.finish()
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::{NATIVE_KNOBS, check_spec, knobs};

    /// A knob function over a spec alone (no environment).
    fn spec(s: &'static str) -> impl Fn(&str) -> Option<String> {
        move |name: &str| {
            s.split(',')
                .filter_map(|kv| kv.split_once('='))
                .find(|(k, _)| *k == name)
                .map(|(_, v)| v.to_owned())
        }
    }

    fn translator() -> ngfxe_xlat_c55x::dispatch::Dispatcher<ngfxe_xlat::exec::Safe> {
        ngfxe_xlat_c55x::dispatch::Dispatcher::new(
            ngfxe_xlat::exec::Safe::new(),
            ngfxe_xlat_c55x::dispatch::DispatchOptions::default(),
        )
    }

    /// Good values are applied; a value a knob does not take is refused, naming the knob and what it takes.
    #[test]
    fn knobs_take_their_words_and_numbers_alone() {
        let mut x = translator();
        knobs(&mut x, &spec("HOT=7,IO=never,RESUME=off,EDGE=all")).expect("good values");
        assert_eq!(x.opts.hot, 7);
        assert!(matches!(x.opts.front.io, ngfxe_xlat_c55x::front::IoMode::Never));
        assert!(!x.opts.front.resumes && !x.opts.edge_first);
        let refused = |s: &'static str| knobs(&mut translator(), &spec(s)).expect_err(s);
        assert_eq!(refused("HOT=7x"), "HOT=7x: HOT takes a number");
        assert_eq!(refused("IO=sometimes"), "IO=sometimes: IO takes first|never|any");
        assert_eq!(refused("RESUME=no"), "RESUME=no: RESUME takes on|off");
    }

    /// A spec names knobs that exist, each as NAME=VALUE.
    #[test]
    fn a_spec_names_knobs_that_exist() {
        assert_eq!(check_spec("HOT=3, IO=first,QPHASES=off", NATIVE_KNOBS), Ok(()));
        assert_eq!(check_spec("", NATIVE_KNOBS), Ok(()));
        for bad in ["HOTT=3", "SIDES", "QPHASES=of"] {
            assert!(check_spec(bad, NATIVE_KNOBS).is_err(), "{bad}");
        }
    }
}
