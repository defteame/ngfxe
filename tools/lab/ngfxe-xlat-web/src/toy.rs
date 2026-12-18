// SPDX-License-Identifier: MPL-2.0

//! **The ARM-shaped toy guest's browser leg** (the proof that the engine assumes no C55x):
//! `ngfxe_xlat_testkit::toy::check` over the browser executor — the toy's blocks lowered to wasm (its soft TLB read
//! inline, a miss's exit, both byte orders), compiled by the engine that runs this module and called through its
//! function table with the toy guest's trampolines (`JsHost<Toy>`) — once with a block's module made at once, once with
//! the executor's defaults (blocks batched, run by the safe executor while they wait), once with the blocks' links
//! followed in the functions' code off, once with the hot blocks placed again a function at a time (a function a
//! block, the turns a few entries apart). No recorded world: the toy needs none.

use ngfxe_xlat_testkit::toy::{Toy, check_back};
use ngfxe_xlat_wasm::exec::{Waiting, WasmExec, WasmOptions};
use ngfxe_xlat_wasm::js::JsHost;
use wasm_bindgen::prelude::wasm_bindgen;

/// The case that places hot blocks a function at a time.
const PARTS: &str = "the hot blocks placed again, a function at a time";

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
    let mut lines = Vec::new();
    let mut failed = None;
    for (name, opts) in cases {
        let host = match JsHost::<Toy>::new() {
            Ok(h) => h,
            Err(e) => {
                failed = Some(format!("no browser executor here: {e:?}"));
                break;
            }
        };
        let exec = WasmExec::new(host, opts);
        match check_back(exec) {
            Ok((_, x)) if name == PARTS && x.stats.regroup_functions < 2 => {
                failed = Some(format!("{name}: {} function(s) placed", x.stats.regroup_functions));
                break;
            }
            Ok((c, x)) => lines.push(format!(
                "{name}: exact; {} block(s) made, {} run(s), {} link(s) followed in the code, {} side exit(s), {} \
                 dropped by a write to their code, {} generation(s); {} data abort(s), {} interrupt(s); {} hot block(s) \
                 placed again in {} function(s)",
                c.stats.made,
                c.stats.runs,
                c.stats.hops,
                c.stats.sides,
                c.stats.dropped,
                c.stats.generations,
                c.aborts,
                c.irqs,
                x.stats.regrouped,
                x.stats.regroup_functions
            )),
            Err(why) => {
                failed = Some(format!("{name}: {why}"));
                break;
            }
        }
    }
    crate::gate_json("toy", &lines, failed.as_deref())
}
