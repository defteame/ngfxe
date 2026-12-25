// SPDX-License-Identifier: MPL-2.0

//! **The ARM-shaped toy guest's browser leg** (the proof that the engine assumes no C55x):
//! `ngfxe_xlat_testkit::toy::check` over the browser executor — the toy's blocks lowered to wasm (its soft TLB read
//! inline, a miss's exit, both byte orders), compiled by the engine that runs this module and called through its
//! function table with the toy guest's trampolines (`JsHost<Toy>`) — once with a block's module made at once, once with
//! the executor's defaults (blocks batched, run by the safe executor while they wait), once with the blocks' links
//! followed in the functions' code off, once with the hot blocks placed again a function at a time (a function a
//! block, the turns a few entries apart), and once with the modules back late and the blocks entered meanwhile compiled
//! at once. No recorded world: the toy needs none.

use ngfxe_xlat::exec::Ctx;
use ngfxe_xlat_testkit::toy::{Toy, check_back};
use ngfxe_xlat_wasm::exec::{Host, Submit, Waiting, WasmExec, WasmOptions};
use ngfxe_xlat_wasm::js::JsHost;
use wasm_bindgen::prelude::wasm_bindgen;

/// The case that places hot blocks a function at a time.
const PARTS: &str = "the hot blocks placed again, a function at a time";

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
}

/// One case's check: what it did, or what differed.
fn case<H: Host<Toy>>(name: &str, host: H, opts: WasmOptions) -> Result<String, String> {
    let (c, x) = check_back(WasmExec::new(host, opts)).map_err(|why| format!("{name}: {why}"))?;
    if name == PARTS && x.stats.regroup_functions < 2 {
        return Err(format!("{name}: {} function(s) placed", x.stats.regroup_functions));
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

/// The toy's check over the wasm executor, as a JSON line `{"kind":"toy","ok":…,"lines":[…],"failed":…}`.
#[wasm_bindgen]
#[allow(unreachable_pub, reason = "a wasm-bindgen export: the module's, not the crate's")]
#[must_use]
pub fn toy_gate() -> String {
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
    ];
    let late = WasmOptions {
        here_after: 1,
        ..WasmOptions::default()
    };
    let host = || JsHost::<Toy>::new().map_err(|e| format!("no browser executor here: {e:?}"));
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
    for r in plain.chain(core::iter::once_with(|| host().and_then(|h| case(LATE, slow(h), late)))) {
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
