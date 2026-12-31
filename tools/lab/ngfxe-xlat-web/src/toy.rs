// SPDX-License-Identifier: MPL-2.0

//! **The ARM-shaped toy guest's browser leg** (the proof that the engine assumes no C55x):
//! `ngfxe_xlat_testkit::toy::check` over the browser executor — the toy's blocks lowered to wasm (its soft TLB read
//! inline, a miss's exit, both byte orders), compiled by the engine that runs this module and called through its
//! function table with the toy guest's trampolines (`JsHost<Toy>`) — once with a block's module made at once, once with
//! the executor's defaults (blocks batched, run by the safe executor while they wait), once with the blocks' links
//! followed in the functions' code off, once with the hot blocks placed again a function at a time (a function a
//! block, the turns a few entries apart), once with the links into other functions followed in the code (each block in
//! a module of its own, so every link but a loop's is one), and once with the modules back late and the blocks entered
//! meanwhile compiled at once. Then programs made from a number (`ngfxe_xlat_testkit::toy::random`: their code rewritten,
//! interrupts and the runs' ends at any step), the links into other functions followed in the code and by the run. No
//! recorded world: the toy needs none.

use ngfxe_xlat::exec::Ctx;
use ngfxe_xlat_testkit::toy::{Toy, check_back, check_random};
use ngfxe_xlat_wasm::exec::{Host, Submit, Waiting, WasmExec, WasmOptions};
use ngfxe_xlat_wasm::js::JsHost;
use wasm_bindgen::prelude::wasm_bindgen;

/// The case that places hot blocks a function at a time.
const PARTS: &str = "the hot blocks placed again, a function at a time";

/// The case whose links into other functions the code follows.
const THROUGH: &str = "links into other functions followed in the code";

/// The case whose modules come back late.
const LATE: &str = "blocks entered while their modules are away compiled at once";

/// The page's host with its modules away for a while, as a maker's are: one comes back at every fourth look.
struct Late {
    js: JsHost<Toy>,
    away: Vec<(u32, Vec<u8>, u32)>,
    tickets: u32,
    looks: u32,
}

impl Host<Toy> for Late {
    fn instantiate(&mut self, module: &[u8], n: u32) -> Result<u32, &'static str> {
        self.js.instantiate(module, n)
    }

    fn submit(&mut self, module: Vec<u8>, n: u32) -> Submit {
        self.tickets += 1;
        self.away.push((self.tickets, module, n));
        Submit::Later(self.tickets)
    }

    fn poll(&mut self) -> Option<(u32, Result<u32, &'static str>)> {
        self.looks += 1;
        if !self.looks.is_multiple_of(4) || self.away.is_empty() {
            return None;
        }
        let (ticket, module, n) = self.away.remove(0);
        Some((ticket, self.js.instantiate(&module, n)))
    }

    fn release(&mut self, index: u32) {
        self.js.release(index);
    }

    fn call(&mut self, index: u32, entry: u32, ctx: &mut Ctx<'_, Toy>) -> i64 {
        self.js.call(index, entry, ctx)
    }

    fn jumps(&self) -> bool {
        self.js.jumps()
    }
}

/// One case's check: what it did, or what differed.
fn case<H: Host<Toy>>(name: &str, host: H, opts: WasmOptions) -> Result<String, String> {
    let (c, x) = check_back(WasmExec::new(host, opts)).map_err(|why| format!("{name}: {why}"))?;
    if name == PARTS && x.stats.regroup_functions < 2 {
        return Err(format!("{name}: {} function(s) placed", x.stats.regroup_functions));
    }
    // the run follows none of a chain's links but those not yet in the code
    if name == THROUGH && (x.stats.through == 0 || c.stats.hops < 20 * x.stats.run_hops) {
        return Err(format!(
            "{name}: {} set, the run followed {} of {}",
            x.stats.through, x.stats.run_hops, c.stats.hops
        ));
    }
    if name == LATE && (x.stats.here == 0 || x.stats.modules == 0) {
        return Err(format!(
            "{name}: {} of them, {} module(s)",
            x.stats.here, x.stats.modules
        ));
    }
    Ok(format!(
        "{name}: exact; {} block(s) made, {} run(s), {} link(s) followed in the code, {} side exit(s), {} dropped by a \
         write to their code, {} generation(s); {} data abort(s), {} interrupt(s); {} hot block(s) placed again in {} \
         function(s); {} compiled at once in {} module(s), {} instruction(s) in safe code",
        c.stats.made,
        c.stats.runs,
        c.stats.hops,
        c.stats.sides,
        c.stats.dropped,
        c.stats.generations,
        c.aborts,
        c.irqs,
        x.stats.regrouped,
        x.stats.regroup_functions,
        x.stats.here,
        x.stats.here_modules,
        x.stats.stood_in
    ))
}

/// The programs `seeds` made from a number, over `host`'s executor with each block in a function of its own and `opts`
/// besides: what they did, or what differed.
fn programs<H: Host<Toy>>(
    name: &str,
    seeds: core::ops::Range<u64>,
    host: &dyn Fn() -> Result<H, String>,
    opts: WasmOptions,
) -> Result<String, String> {
    let (mut hops, mut run, mut dropped, mut irqs) = (0, 0, 0, 0);
    let n = seeds.end - seeds.start;
    for seed in seeds {
        // every other program's blocks in functions of several
        let opts = WasmOptions {
            batch: if seed % 2 == 0 { 1 } else { 4 },
            flush_after: 2,
            ..opts
        };
        let (c, x) =
            check_random(WasmExec::new(host()?, opts), seed).map_err(|why| format!("{name}, program {seed}: {why}"))?;
        hops += c.stats.hops;
        run += x.stats.run_hops;
        dropped += c.stats.dropped;
        irqs += c.irqs;
    }
    if opts.through && hops < 4 * run {
        return Err(format!("{name}: the run followed {run} of {hops} links"));
    }
    Ok(format!(
        "{n} programs from a number, {name}: exact; {hops} link(s) followed, {run} of them by the run; {dropped} block(s) \
         dropped by a write to their code, {irqs} interrupt(s)"
    ))
}

/// The toy's check over the wasm executor, as a JSON line `{"kind":"toy","ok":…,"lines":[…],"failed":…}`.
#[wasm_bindgen]
#[allow(unreachable_pub, reason = "a wasm-bindgen export: the module's, not the crate's")]
#[must_use]
pub fn toy_gate() -> String {
    toy_run(12)
}

/// [`toy_gate`] with `n` programs made from a number.
#[wasm_bindgen]
#[allow(unreachable_pub, reason = "a wasm-bindgen export: the module's, not the crate's")]
#[must_use]
pub fn toy_run(n: u32) -> String {
    let through = WasmOptions {
        batch: 1,
        through: true,
        ..WasmOptions::default()
    };
    let cases = [
        (
            "a module a block",
            WasmOptions {
                batch: 1,
                waiting: Waiting::Interpret,
                ..WasmOptions::default()
            },
        ),
        ("the defaults", WasmOptions::default()),
        (
            "no links in a function's code",
            WasmOptions {
                batch: 1,
                in_function: false,
                ..WasmOptions::default()
            },
        ),
        (
            PARTS,
            WasmOptions {
                batch: 1,
                group_bytes: 0,
                regroup_after: 8,
                regroup_every: 1,
                ..WasmOptions::default()
            },
        ),
        (THROUGH, through),
    ];
    let late = WasmOptions {
        here_after: 1,
        ..WasmOptions::default()
    };
    let host = || {
        JsHost::<Toy>::new()
            .map(JsHost::with_jumps)
            .map_err(|e| format!("no browser executor here: {e:?}"))
    };
    let slow = |js| Late {
        js,
        away: Vec::new(),
        tickets: 0,
        looks: 0,
    };
    let mut lines = Vec::new();
    let mut failed = None;
    let plain = cases
        .into_iter()
        .map(|(name, opts)| host().and_then(|h| case(name, h, opts)));
    let seeds = 0..u64::from(n);
    let made = |name, opts| programs(name, seeds.clone(), &host, opts);
    // the modules late too, their blocks compiled here meanwhile: a block moves while links lead to it
    let moving = WasmOptions {
        here_after: 1,
        ..through
    };
    let rest: [&dyn Fn() -> Result<String, String>; 4] = [
        &|| host().and_then(|h| case(LATE, slow(h), late)),
        &|| made("links between functions in the code", through),
        &|| {
            made(
                "links between functions by the run",
                WasmOptions {
                    through: false,
                    ..through
                },
            )
        },
        &|| {
            programs(
                "modules late, links in the code",
                seeds.clone(),
                &|| host().map(slow),
                moving,
            )
        },
    ];
    for r in plain.chain(rest.iter().map(|f| f())) {
        match r {
            Ok(line) => lines.push(line),
            Err(why) => {
                failed = Some(why);
                break;
            }
        }
    }
    crate::gate_json("toy", &lines, failed.as_deref())
}
