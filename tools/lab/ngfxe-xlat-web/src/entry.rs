// SPDX-License-Identifier: MPL-2.0

//! A block entry's cost in this engine (the native measurement, made here in wasm): a loop of `bundles` bundles (`NOP`s
//! and a branch back) made one block, run `runs` times — linked to itself (one dispatcher call: the chain) and entered
//! anew each time (a dispatcher call a run) — by the wasm executor and by the safe executor. What it measures is the
//! dispatcher's hot path and the call into a generated module (`call_indirect` across instances), apart from any
//! block's work.

use std::fmt::Write as _;

use ngfxe_xlat::exec::{Executor, Safe};
use ngfxe_xlat_c55x::C55x;
use ngfxe_xlat_c55x::dispatch::{DispatchOptions, Dispatcher};
use ngfxe_xlat_testkit::replay::loop_world;
use ngfxe_xlat_wasm::exec::{WasmExec, WasmOptions};
use ngfxe_xlat_wasm::js::JsHost;
use wasm_bindgen::prelude::wasm_bindgen;

/// Runs the loop `runs` times by `xl`: the seconds, the entries and the linked entries.
fn time<E: Executor<C55x>>(
    xl: &mut Dispatcher<E>,
    bundles: u32,
    runs: u64,
    now: &dyn Fn() -> f64,
) -> Result<(f64, u64, u64), String> {
    let (mut core, mut bus) = loop_world(bundles);
    // warm: the block made (and its module compiled)
    for _ in 0..4 {
        let _ = xl.try_run(&mut core, &mut bus, u64::from(bundles), None);
    }
    xl.stats = ngfxe_xlat_c55x::dispatch::Stats::default();
    let t0 = now();
    let mut done = 0u64;
    let want = runs * u64::from(bundles);
    while done < want {
        done += xl
            .try_run(&mut core, &mut bus, want - done, None)
            .map_err(|why| format!("no block ran: {why}"))?;
    }
    Ok((now() - t0, xl.stats.entries, xl.stats.linked))
}

/// The loop's cost by the wasm executor and the safe one, linked and entered anew: JSON lines, one a case.
///
/// # Errors
/// No browser executor here; a block that did not run.
#[wasm_bindgen]
#[allow(unreachable_pub, reason = "a wasm-bindgen export: the module's, not the crate's")]
pub fn entry(bundles: u32, runs: u32) -> Result<String, String> {
    let clock = crate::web::Clock::new();
    let now = || clock.secs();
    let bundles = bundles.max(1);
    let runs = u64::from(runs.max(1));
    let mut out = String::new();
    for chain in [true, false] {
        let opts = DispatchOptions {
            chain,
            ..DispatchOptions::default()
        };
        let host = JsHost::<C55x>::new().map_err(|e| format!("no browser executor here: {e:?}"))?;
        let mut w = Dispatcher::new(WasmExec::new(host, WasmOptions::default()), opts);
        let (sw, ew, lw) = time(&mut w, bundles, runs, &now)?;
        let mut s = Dispatcher::new(Safe::new(), opts);
        let (ss, es, ls) = time(&mut s, bundles, runs, &now)?;
        for (exec, secs, entries, linked) in [("wasm", sw, ew, lw), ("safe", ss, es, ls)] {
            let _ = writeln!(
                out,
                "{{\"kind\":\"entry\",\"exec\":\"{exec}\",\"bundles\":{bundles},\"chain\":{chain},\"runs\":{runs},\
                 \"ns_a_run\":{:.3},\"ns_a_bundle\":{:.3},\"entries\":{entries},\"linked\":{linked}}}",
                secs * 1e9 / entries.max(1) as f64,
                secs * 1e9 / (runs * u64::from(bundles)) as f64
            );
        }
    }
    Ok(out)
}
