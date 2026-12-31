// SPDX-License-Identifier: MPL-2.0

//! **The translator over a recorded world** (a measurement aid): replays of a world (`NGFXE_CACHE/xlat-worlds/*.xlw`)
//! by the interpreter and the translator — exactness (the lockstep), coverage (why the interpreter ran), speed (the
//! one-process interleaved A/B) — and a look at the blocks' code.
//!
//! ```text
//! ngfxe-lab xlat replay WORLD [--interp] [--lockstep] [--no-chain] [--diag] [--rows] [--rounds N] [--cut-steps]
//!                       [--every-bundle] [--limit N] [--slow LO:HI] [--io any|first|never] [--dump PC] [--zeros]
//!                       (--io never: every I/O access and other page's word interpreted -- an event never in a block)
//! ngfxe-lab xlat ab WORLD... [--rounds N] [--exec safe|native] [--limit N] [--io any|first|never]
//!                       (the interleaved A/B: the interpreter and the translator, warm)
//! ngfxe-lab xlat abx WORLD... --a "FLAGS" --b "FLAGS" [--rounds N] [--cycles]   (two translators, alternated)
//! ngfxe-lab xlat entry [--exec safe|native] [--bundles N] [--runs N]   (a block entry's cost: a loop, linked and not)
//! ngfxe-lab xlat hot WORLD [--top N] [--listing] [--wasm DIR]          (the hottest blocks' IR and code)
//! ngfxe-lab xlat listing REPORT [--top N]                              (a machine run's hot blocks, lowered again)
//! ngfxe-lab xlat wasm-of REPORT DIR [--top N] [--variant NAME=SPEC] [--group] [--groups B]
//! ngfxe-lab xlat trace WORLD FROM N | first WORLD | at WORLD PC [N] | dis WORLD AT [N]   (the interpreter's view)
//! ```
//!
//! A measurement belongs on a quiet machine; anywhere else a run only checks the tool. `replay`'s count of the safe
//! executor's operations needs the crate's `ops` feature
//! (`cargo run --release -p ngfxe-lab --features ops -- xlat replay …`).

mod ab;

use std::process::ExitCode;

use ngfxe_testkit::cpu::wall_secs;
use ngfxe_xlat::exec::Safe;
use ngfxe_xlat_c55x::dispatch::DispatchOptions;
use ngfxe_xlat_testkit::replay::{ReplayOptions, Report, World, replay, translator};

/// The calling thread's cycles in billions (a replay's time as the thread's own cycles, a loaded host's other
/// processes out of it: the testkit's `cpu::thread_cycles`), or the wall clock's seconds where the host has no such
/// counter here.
pub(crate) fn gcycles() -> f64 {
    ngfxe_testkit::cpu::thread_cycles().map_or_else(wall_secs, |c| c as f64 * 1e-9)
}

pub(crate) fn arg<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
}

/// An address as the commands write one: one to eight hexadecimal digits, no sign and no `0x`.
fn address(v: &str) -> Result<u32, String> {
    let padded = format!("{v:0>8}");
    (1..=8)
        .contains(&v.len())
        .then(|| ngfxe_bytes::hex::unhex::<4>(&padded))
        .flatten()
        .map(u32::from_be_bytes)
        .ok_or_else(|| format!("{v}: not a hexadecimal address"))
}

/// A report's block code: the wire's bytes as hexadecimal digits, two a byte; `None` for anything else.
fn block_code(hex: &str) -> Option<ngfxe_xlat::ir::Func> {
    ngfxe_xlat::wire::func_of(&ngfxe_bytes::hex::unhex_vec(hex.as_bytes())?).ok()
}

pub(crate) fn flag(args: &[String], name: &str) -> bool {
    args.iter().any(|a| a == name)
}

pub(crate) fn show(what: &str, r: &Report) {
    let d = &r.dispatch;
    println!(
        "{what}: {} steps, {} instructions, diverged {}, lead3 {:016x}, mem {:016x}, {:.3} s ({:.2} ns/instr); translated {:.2} % \
         ({} instr); entries {} (linked {}), exits [variant, end, side] {:?}; blocks {} made {} (failed {}), IR {}; content checks {} \
         dropped {}; lockstep mismatches {}",
        r.steps,
        r.instructions,
        r.diverged,
        r.lead3,
        r.mem,
        r.seconds,
        r.seconds * 1e9 / r.instructions.max(1) as f64,
        100.0 * r.coverage(),
        r.x_instr,
        d.entries,
        d.linked,
        d.exits,
        r.blocks,
        d.translated,
        d.failed,
        d.ir,
        d.verified,
        d.dropped,
        r.mismatches,
    );
    for m in &r.first_mismatch {
        println!("  mismatch: {m}");
    }
}

fn diag(r: &Report, rows: bool) {
    let all = r.instructions.max(1) as f64;
    for (why, n) in r.interp_by.iter().take(40) {
        println!("  interpreted {:6.2} % ({n}): {why}", 100.0 * *n as f64 / all);
    }
    if rows {
        for ((why, pc), n) in r.interp_pcs.iter().take(60) {
            println!("    at {pc:06X} {:6.3} % {why}", 100.0 * *n as f64 / all);
        }
        for ((why, rows), n) in r.interp_rows.iter().take(400) {
            println!("    {:6.3} % {why}: {rows}", 100.0 * *n as f64 / all);
        }
    }
}

/// `--io`'s mode: `never`, `first` or `any` (the default).
fn io_mode(v: Option<&str>) -> Result<ngfxe_xlat_c55x::front::IoMode, String> {
    match v {
        Some("never") => Ok(ngfxe_xlat_c55x::front::IoMode::Never),
        Some("first") => Ok(ngfxe_xlat_c55x::front::IoMode::FirstBundle),
        None | Some("any") => Ok(ngfxe_xlat_c55x::front::IoMode::Any),
        Some(other) => Err(format!("--io {other}: never|first|any")),
    }
}

pub(crate) fn opts_of(args: &[String]) -> ReplayOptions {
    let mut d = DispatchOptions {
        chain: !flag(args, "--no-chain"),
        ..DispatchOptions::default()
    };
    // the budget checked at every bundle: a segment of one
    if flag(args, "--every-bundle") {
        d.front.segment = 1;
    }
    d.front.resumes = !flag(args, "--resume-off");
    d.front.slow_pages = flag(args, "--slow-pages");
    d.front.io = io_mode(arg(args, "--io")).unwrap_or_else(|e| panic!("{e}"));
    ReplayOptions {
        translate: !flag(args, "--interp"),
        dispatch: d,
        lockstep: flag(args, "--lockstep"),
        cut_steps: flag(args, "--cut-steps"),
        snap_at: 0,
        diag: flag(args, "--diag"),
    }
}

pub(crate) fn load_world(path: &str, args: &[String]) -> World {
    let bytes = std::fs::read(path).expect("read the world");
    let w = World::from_bytes(&bytes).expect("a world");
    match arg(args, "--limit").and_then(|v| v.parse().ok()) {
        Some(n) => w.truncated(n),
        None => w,
    }
}

fn replay_cmd(args: &[String]) {
    let w = load_world(&args[2], args);
    eprintln!(
        "world `{}`: {} steps, {} events, {} port reads, {} input changes, {} rewrites",
        w.label,
        w.steps.len(),
        w.events.len(),
        w.io.len(),
        w.lines.len(),
        w.rewrites.len()
    );
    let o = opts_of(args);
    let slow = arg(args, "--slow").map(|s| {
        let (a, b) = s.split_once(':').unwrap_or_else(|| panic!("--slow {s}: LO:HI"));
        (
            address(a).unwrap_or_else(|e| panic!("--slow {e}")),
            address(b).unwrap_or_else(|e| panic!("--slow {e}")),
        )
    });
    let dump = arg(args, "--dump").map(|v| address(v).unwrap_or_else(|e| panic!("--dump {e}")));
    let zeros = flag(args, "--zeros");
    let mut o = o;
    if dump.is_some() || zeros {
        o.dispatch.keep_ir = true;
    }
    let mut xl = translator(Safe::new(), &o);
    if let Some((lo, hi)) = slow {
        xl.mark_slow(lo, hi);
    }
    let rounds: usize = arg(args, "--rounds").and_then(|v| v.parse().ok()).unwrap_or(0);
    let r = replay(&w, None, &mut xl, o, &wall_secs);
    // The safe executor's operations, deterministic -- the blocks' work a translated instruction (the crate's `ops`
    // feature)
    #[cfg(feature = "ops")]
    println!(
        "ops: {} of the safe executor's operations, {:.3} a translated instruction",
        xl.exec.ops,
        xl.exec.ops as f64 / r.x_instr.max(1) as f64
    );
    show(
        if o.translate {
            "translated (cold)"
        } else {
            "interpreter"
        },
        &r,
    );
    if o.diag {
        diag(&r, flag(args, "--rows"));
    }
    if zeros {
        let mut vs: Vec<_> = xl.cache.variants().filter(|v| v.zero > 0).collect();
        vs.sort_by_key(|v| core::cmp::Reverse(v.zero));
        for v in vs.iter().take(6) {
            println!(
                "variant at {:06X}: runs {} zero {} bundles {} end `{}` checks {:x?}; rows {:?}
{}",
                v.pc,
                v.runs,
                v.zero,
                v.bundles,
                v.end,
                v.checks,
                v.rows
                    .iter()
                    .map(|r| ngfxe_isa_c55x::table::ROWS[usize::from(*r)].syntax)
                    .collect::<Vec<_>>(),
                if v.bundles < 8 {
                    v.func.as_ref().map(ngfxe_xlat::ir::dump).unwrap_or_default()
                } else {
                    String::new()
                }
            );
        }
    }
    if let Some(pc) = dump {
        for v in xl.cache.variants().filter(|v| v.pc == pc) {
            println!(
                "variant at {pc:06X}: key {:x?} checks {:x?} runs {} zero {} bundles {} end `{}`; rows {:?}
{}",
                v.key,
                v.checks,
                v.runs,
                v.zero,
                v.bundles,
                v.end,
                v.rows
                    .iter()
                    .map(|r| ngfxe_isa_c55x::table::ROWS[usize::from(*r)].syntax)
                    .collect::<Vec<_>>(),
                v.func.as_ref().map(ngfxe_xlat::ir::dump).unwrap_or_default()
            );
        }
    }
    if rounds > 0 {
        // the interpreter and the warm translator alternated in one process (the medians of their times)
        let (mut ti, mut tx) = (Vec::new(), Vec::new());
        let oi = ReplayOptions {
            translate: false,
            lockstep: false,
            diag: false,
            ..o
        };
        let ox = ReplayOptions {
            lockstep: false,
            diag: false,
            ..o
        };
        for _ in 0..rounds {
            let mut xi = translator(Safe::new(), &oi);
            let ri = replay(&w, None, &mut xi, oi, &wall_secs);
            let rx = replay(&w, None, &mut xl, ox, &wall_secs);
            show("interpreter", &ri);
            show("translated (warm)", &rx);
            ti.push(ri.seconds);
            tx.push(rx.seconds);
        }
        let (mi, mx) = (ab::median(ti), ab::median(tx));
        println!(
            "median of {rounds}: interpreter {mi:.3} s, translated (safe executor) {mx:.3} s: {:.3}x ({:.2} and {:.2} ns an instruction)",
            mi / mx,
            mi * 1e9 / r.instructions as f64,
            mx * 1e9 / r.instructions as f64
        );
    }
}

/// `hot WORLD [--top N] [--listing]`: the blocks that ran the most bundles (block by block, the safe executor: every
/// entry counted), each its IR and, with `--listing`, the desktop executor's machine code.
fn hot_cmd(args: &[String]) {
    let w = load_world(&args[2], args);
    let mut o = opts_of(args);
    o.dispatch.chain = false;
    o.dispatch.keep_ir = true;
    o.lockstep = false;
    let mut xl = translator(Safe::new(), &o);
    let r = replay(&w, None, &mut xl, o, &wall_secs);
    show("translated", &r);
    let top: usize = arg(args, "--top").and_then(|v| v.parse().ok()).unwrap_or(5);
    let mut vs: Vec<_> = xl.cache.variants().collect();
    vs.sort_by_key(|v| core::cmp::Reverse(v.runs * u64::from(v.bundles)));
    let mut native = flag(args, "--listing").then(|| {
        ngfxe_xlat_native::Native::<ngfxe_xlat_c55x::C55x>::new(ngfxe_xlat_native::NativeOptions::default())
            .expect("the native executor")
    });
    for v in vs.iter().take(top) {
        println!(
            "==== variant at {:06X}: runs {} bundles {} ir {} end `{}`; rows {:?}",
            v.pc,
            v.runs,
            v.bundles,
            v.func.as_ref().map_or(0, ngfxe_xlat::ir::Func::size),
            v.end,
            v.rows
                .iter()
                .map(|r| ngfxe_isa_c55x::table::ROWS[usize::from(*r)].syntax)
                .collect::<Vec<_>>()
        );
        if let Some(f) = v.func.as_ref() {
            println!("{}", ngfxe_xlat::ir::dump(f));
            // the browser executor's module of this one block, for wasm-dis
            if let Some(dir) = arg(args, "--wasm") {
                let lw = ngfxe_xlat_wasm::lower::Lowering::default();
                let m =
                    ngfxe_xlat_wasm::lower::module(&[ngfxe_xlat_wasm::lower::lower::<ngfxe_xlat_c55x::C55x>(&[f], lw)]);
                let _ = std::fs::write(format!("{dir}/{:06x}-{}.wasm", v.pc, v.runs), m);
            }
            if let Some(n) = native.as_mut() {
                println!("---- machine code\n{}", n.listing(f));
            }
        }
    }
}

/// `listing REPORT [--top N]`: the hot blocks of a machine's run (`ngfxe-bench`'s `NGFXE_XLAT_DUMP=N` report, each
/// block's code as the wire's bytes) lowered again by the desktop executor -- each block's machine code, and its count
/// of machine instructions.
fn listing_cmd(args: &[String]) {
    let text = std::fs::read_to_string(&args[2]).expect("read the report");
    let top: usize = arg(args, "--top").and_then(|v| v.parse().ok()).unwrap_or(usize::MAX);
    let mut native =
        ngfxe_xlat_native::Native::<ngfxe_xlat_c55x::C55x>::new(ngfxe_xlat_native::NativeOptions::default())
            .expect("the native executor");
    let mut head = String::new();
    let mut k = 0;
    for line in text.lines() {
        if line.starts_with("xlat      hot block at ") {
            head = line.to_owned();
        }
        let Some(hex) = line.strip_prefix("xlat      hot block's code ") else {
            continue;
        };
        if k >= top {
            break;
        }
        k += 1;
        let Some(f) = block_code(hex) else {
            println!("{head}: not a block's code");
            continue;
        };
        let l = native.listing(&f);
        let n = l
            .lines()
            .filter(|x| {
                let t = x.trim_start();
                !t.is_empty() && !t.starts_with("unwind") && !t.starts_with("block") && !t.ends_with(':')
            })
            .count();
        println!(
            "==== {head}; {n} machine instructions
{}
---- machine code
{l}",
            ngfxe_xlat::ir::dump(&f)
        );
    }
}

/// `wasm-of REPORT DIR [--top N] [--variant NAME=SPEC ...]`: the hot blocks of a machine's run (`ngfxe-bench`'s
/// `NGFXE_XLAT_DUMP=N` report, or the bench's wasm module's `--knobs DUMP=N`) each lowered by the browser executor as a
/// module of its one block — `DIR/<rank>-<variant>.wasm`, a variant's SPEC the lowering's levers set (`homes=0,...`;
/// `base` the defaults) — for an engine to compile and a look at its machine code; and each block's count of machine
/// instructions as the desktop executor makes it (`DIR/native.tsv`).
fn wasm_of_cmd(args: &[String]) {
    use ngfxe_xlat_wasm::lower::{Lowering, lower, module};
    let text = std::fs::read_to_string(&args[2]).expect("read the report");
    let dir = &args[3];
    std::fs::create_dir_all(dir).expect("the folder");
    let top: usize = arg(args, "--top").and_then(|v| v.parse().ok()).unwrap_or(usize::MAX);
    let mut variants: Vec<(String, Lowering)> = vec![("base".to_owned(), Lowering::default())];
    for (i, a) in args.iter().enumerate() {
        if a != "--variant" {
            continue;
        }
        let Some((name, spec)) = args.get(i + 1).and_then(|v| v.split_once('=')) else {
            continue;
        };
        let mut l = Lowering::default();
        for kv in spec.split(',').filter(|x| !x.is_empty()) {
            let Some((k, v)) = kv.split_once(':') else { continue };
            let on = v != "0";
            match k {
                "chain" => l.chain = on,
                _ => panic!("{k}: not a lever"),
            }
        }
        variants.push((name.to_owned(), l));
    }
    let mut native =
        ngfxe_xlat_native::Native::<ngfxe_xlat_c55x::C55x>::new(ngfxe_xlat_native::NativeOptions::default())
            .expect("the native executor");
    let mut tsv = String::from("rank\theader\tir\tnative\n");
    let mut head = String::new();
    let mut k = 0;
    // `--groups B`: the hot blocks in order, in group functions of B bytes of code at most as the executor makes them
    // (each with its chain points' cells at made-up addresses), under the first variant's lowering
    let mut all: Vec<ngfxe_xlat::ir::Func> = Vec::new();
    for line in text.lines() {
        if let Some(h) = line.strip_prefix("xlat      hot block at ") {
            head = h.to_owned();
        }
        let Some(hex) = line.strip_prefix("xlat      hot block's code ") else {
            continue;
        };
        if k >= top {
            break;
        }
        let Some(f) = block_code(hex) else {
            continue;
        };
        all.push(f.clone());
        for (name, l) in &variants {
            let m = module(&[lower::<ngfxe_xlat_c55x::C55x>(&[&f], *l)]);
            std::fs::write(format!("{dir}/{k:03}-{name}.wasm"), m).expect("write a module");
            // `--group`: the block twice in a group function, its chain points' cells at made-up addresses (never
            // followed: a cell of zeros), for a look at the link routine and the group's own code
            if flag(args, "--group") {
                use ngfxe_xlat::exec::abi::chain_exit;
                use ngfxe_xlat_wasm::lower::{GroupBlock, frag, lower_group};
                let fr = frag::<ngfxe_xlat_c55x::C55x>(&f, *l);
                let cells: Vec<(i64, u32)> = f
                    .chains
                    .iter()
                    .enumerate()
                    .map(|(p, site)| (chain_exit(*site, p), 0x1_0000 + 0x100 * p as u32))
                    .collect();
                let blocks = [
                    GroupBlock {
                        frag: &fr,
                        slot: 0,
                        cells: &cells,
                    },
                    GroupBlock {
                        frag: &fr,
                        slot: 1,
                        cells: &cells,
                    },
                ];
                let m = module(&[lower_group::<ngfxe_xlat_c55x::C55x>(&blocks, 0, *l, false)]);
                std::fs::write(format!("{dir}/{k:03}-{name}-group.wasm"), m).expect("write a module");
            }
        }
        let n = native
            .listing(&f)
            .lines()
            .filter(|x| {
                let t = x.trim_start();
                !t.is_empty() && !t.starts_with("unwind") && !t.starts_with("block") && !t.ends_with(':')
            })
            .count();
        std::fs::write(format!("{dir}/{k:03}.ir.txt"), ngfxe_xlat::ir::dump(&f)).expect("write the IR");
        std::fs::write(format!("{dir}/{k:03}.native.txt"), native.listing(&f)).expect("write the listing");
        tsv.push_str(&format!("{k}\t{head}\t{}\t{n}\n", f.size()));
        k += 1;
    }
    std::fs::write(format!("{dir}/native.tsv"), tsv).expect("write the table");
    if let Some(cap) = arg(args, "--groups").and_then(|v| v.parse::<usize>().ok()) {
        groups_of(dir, &all, variants[0].1, cap);
    }
    println!("{k} block(s), {} variant(s) into {dir}", variants.len());
}

/// `wasm-of … --groups B`: blocks `all` in order in group functions of `cap` bytes of code at most, as the browser
/// executor makes them (each block's chain points' cells at made-up addresses, never followed), each written as a
/// module `DIR/groups<B>-<n>.wasm`.
fn groups_of(dir: &str, all: &[ngfxe_xlat::ir::Func], l: ngfxe_xlat_wasm::lower::Lowering, cap: usize) {
    use ngfxe_xlat::exec::abi::chain_exit;
    use ngfxe_xlat_wasm::lower::{GroupBlock, frag, lower_group, module};
    let frags: Vec<_> = all.iter().map(|f| frag::<ngfxe_xlat_c55x::C55x>(f, l)).collect();
    let cells: Vec<Vec<(i64, u32)>> = all
        .iter()
        .enumerate()
        .map(|(b, f)| {
            f.chains
                .iter()
                .enumerate()
                .map(|(p, site)| (chain_exit(*site, p), 0x1_0000 + 0x1000 * b as u32 + 0x100 * p as u32))
                .collect()
        })
        .collect();
    let out = |r: core::ops::Range<usize>, g: usize| {
        let blocks: Vec<GroupBlock<'_>> = r
            .clone()
            .map(|i| GroupBlock {
                frag: &frags[i],
                slot: i as u32,
                cells: &cells[i],
            })
            .collect();
        let m = module(&[lower_group::<ngfxe_xlat_c55x::C55x>(&blocks, 0, l, false)]);
        std::fs::write(format!("{dir}/groups{cap}-{g:03}.wasm"), m).expect("write a module");
        let ids: Vec<String> = r.map(|i| i.to_string()).collect();
        println!("groups{cap}-{g:03}: blocks {}", ids.join(" "));
    };
    let (mut start, mut size, mut g) = (0, 0, 0);
    for (i, fr) in frags.iter().enumerate() {
        let b = fr.len() + 24 + 40 * cells[i].len();
        if i > start && size + b > cap {
            out(start..i, g);
            g += 1;
            start = i;
            size = 0;
        }
        size += b;
    }
    if start < frags.len() {
        out(start..frags.len(), g);
    }
}

const USAGE: &str = "usage: ngfxe-lab xlat replay|ab|abx|entry|hot|listing|wasm-of|trace|first|at|dis ... (the module's \
                     docs)";

/// `ngfxe-lab xlat COMMAND …`: the exit code.
pub(crate) fn main(rest: &[String]) -> ExitCode {
    let args: Vec<String> = std::iter::once(String::from("ngfxe-lab xlat"))
        .chain(rest.iter().cloned())
        .collect();
    match args.get(1).map(String::as_str) {
        Some("replay") => replay_cmd(&args),
        Some("hot") => hot_cmd(&args),
        Some("listing") => listing_cmd(&args),
        Some("wasm-of") => wasm_of_cmd(&args),
        Some("trace") => {
            // the interpreter alone from the start to step FROM, then N steps shown (the world's lines and events kept)
            use ngfxe_cpu_c55x::{Config, LEAD3_SECTION, Lead3};
            use ngfxe_emu_core::{IrqInputs, Processor};
            use ngfxe_xlat_testkit::replay::WorldBus;
            let w = load_world(&args[2], &args);
            let from: usize = args[3].parse().unwrap();
            let n: usize = args[4].parse().unwrap();
            let mut core: Box<Lead3<WorldBus>> = Box::new(Lead3::new(Config::lead3()));
            ngfxe_emu_state::load(LEAD3_SECTION.name, &mut *core, &w.lead3).expect("lead3");
            let mut bus = WorldBus::new(&w);
            let (mut ev, mut li, mut lines) = (0usize, 0usize, u64::MAX);
            for k in 0..(from + n).min(w.steps.len()) {
                while ev < w.events.len() && w.events[ev].step as usize <= k {
                    let e = w.events[ev];
                    ev += 1;
                    bus.set_word(e.word, e.value);
                    core.invalidate(e.word * 2, e.word * 2 + 2);
                }
                while li + 1 < w.lines.len() && w.lines[li + 1].0 as usize <= k {
                    li += 1;
                }
                let l = w.lines.get(li).filter(|l| l.0 as usize <= k).map_or(0, |l| l.1);
                if l != lines {
                    lines = l;
                    core.set_irq_inputs(IrqInputs(l));
                }
                let pc = core.regs().pc;
                let st = core.step(&mut bus);
                if k >= from {
                    let r = core.regs();
                    println!(
                        "step {k}: {pc:06X} {st:?} entry {:?} bundle {:?} instret {} cycles {} st1 {:04X} ifr {:04X?} ier {:04X?} lines {:x} lc {:02X} rptc {} intm_window {} ar {:04X?} sp {:04X}",
                        core.last().entry,
                        core.last().bundle,
                        core.instret(),
                        core.cycles(),
                        r.st[1],
                        r.ifr,
                        r.ier,
                        lines,
                        r.loop_ctx,
                        r.rptc,
                        r.intm_window,
                        r.ar,
                        r.sp
                    );
                }
            }
        }
        Some("first") => {
            // the world's first steps on the interpreter: where the core stands, what the recording says
            use ngfxe_cpu_c55x::{Config, LEAD3_SECTION, Lead3};
            use ngfxe_xlat_testkit::replay::WorldBus;
            let w = load_world(&args[2], &args);
            let mut core: Box<Lead3<WorldBus>> = Box::new(Lead3::new(Config::lead3()));
            ngfxe_emu_state::load(LEAD3_SECTION.name, &mut *core, &w.lead3).expect("lead3");
            let mut bus = WorldBus::new(&w);
            println!(
                "lines in the section {:#x}; the world's first changes {:x?}; ifr {:x?} ier {:x?} st1 {:x}",
                core.regs().lines,
                &w.lines[..w.lines.len().min(4)],
                core.regs().ifr,
                core.regs().ier,
                core.regs().st[1]
            );
            use ngfxe_emu_core::Processor;
            if let Some(l) = w.lines.first() {
                core.set_irq_inputs(ngfxe_emu_core::IrqInputs(l.1));
            }
            for k in 0..8 {
                let pc = core.regs().pc;
                let st = core.step(&mut bus);
                println!(
                    "step {k}: pc {pc:06X} -> {st:?}, ran {:?}, recorded {:?} (entry {}), stop {:?}, idle {}",
                    core.last().bundle,
                    w.steps[k].bundle,
                    w.steps[k].entry,
                    core.stopped(),
                    core.regs().idle
                );
            }
        }
        Some("at") => {
            // the interpreter alone, the registers at the first N visits of PC (hex)
            use ngfxe_cpu_c55x::{Config, LEAD3_SECTION, Lead3};
            use ngfxe_emu_core::{IrqInputs, Processor};
            use ngfxe_xlat_testkit::replay::WorldBus;
            let w = load_world(&args[2], &args);
            let at = address(&args[3]).unwrap_or_else(|e| panic!("PC {e}"));
            let n: usize = args.get(4).and_then(|v| v.parse().ok()).unwrap_or(4);
            let mut core: Box<Lead3<WorldBus>> = Box::new(Lead3::new(Config::lead3()));
            ngfxe_emu_state::load(LEAD3_SECTION.name, &mut *core, &w.lead3).expect("lead3");
            let mut bus = WorldBus::new(&w);
            let (mut ev, mut li, mut lines, mut seen) = (0usize, 0usize, u64::MAX, 0usize);
            for k in 0..w.steps.len() {
                while ev < w.events.len() && w.events[ev].step as usize <= k {
                    let e = w.events[ev];
                    ev += 1;
                    bus.set_word(e.word, e.value);
                    core.invalidate(e.word * 2, e.word * 2 + 2);
                }
                while li + 1 < w.lines.len() && w.lines[li + 1].0 as usize <= k {
                    li += 1;
                }
                let l = w.lines.get(li).filter(|l| l.0 as usize <= k).map_or(0, |l| l.1);
                if l != lines {
                    lines = l;
                    core.set_irq_inputs(IrqInputs(l));
                }
                if core.regs().pc == at {
                    let r = core.regs();
                    println!(
                        "step {k}: st {:04X?} dp {:04X} dph {:02X} mdp05 {:02X} mdp67 {:02X} sph {:02X} sp {:04X} ar {:04X?} t {:04X?} cdp {:04X} bk {:04X?} bsa {:04X?} ac {:010X?} lc {:02X} xcc {}",
                        r.st,
                        r.dp,
                        r.dph,
                        r.mdp05,
                        r.mdp67,
                        r.sph,
                        r.sp,
                        r.ar,
                        r.t,
                        r.cdp,
                        r.bk,
                        r.bsa,
                        r.ac,
                        r.loop_ctx,
                        r.flow.xcc
                    );
                    seen += 1;
                    if seen >= n {
                        break;
                    }
                }
                let _ = core.step(&mut bus);
            }
        }
        Some("ab") => ab::ab_cmd(&args),
        Some("abx") => ab::abx_cmd(&args),
        Some("entry") => ab::entry_cmd(&args),
        Some("dis") => {
            // the instructions from byte address AT (hex), N of them, in the world's memory at the start
            let w = load_world(&args[2], &args);
            let mem = w.memory();
            let mut at = address(&args[3]).unwrap_or_else(|e| panic!("AT {e}"));
            let n: usize = args.get(4).and_then(|v| v.parse().ok()).unwrap_or(8);
            for _ in 0..n {
                let a = at as usize;
                let Some(bytes) = mem.get(a..a + 8) else { break };
                let i = ngfxe_isa_c55x::decode::decode(bytes);
                let d = ngfxe_isa_c55x::disasm::Disasm::new(&i, at, ngfxe_isa_c55x::operand::Modes::default());
                println!("{at:06X}: {:02X?} {d}", &bytes[..usize::from(i.len.max(1))]);
                at += u32::from(i.len.max(1));
            }
        }
        _ => {
            println!("{USAGE}");
            return ExitCode::from(2);
        }
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use ngfxe_xlat_c55x::front::IoMode;

    use super::{ab::median, address, block_code, io_mode};

    #[test]
    fn io_takes_its_three_words() {
        assert!(matches!(io_mode(None), Ok(IoMode::Any)));
        assert!(matches!(io_mode(Some("first")), Ok(IoMode::FirstBundle)));
        assert_eq!(
            io_mode(Some("often")).err().as_deref(),
            Some("--io often: never|first|any")
        );
    }

    #[test]
    fn the_median_is_the_middle_or_the_mean_of_the_middle_two() {
        assert_eq!(median(vec![3.0, 1.0, 2.0]), 2.0);
        assert_eq!(median(vec![4.0, 1.0, 3.0, 2.0]), 2.5);
        assert!(median(Vec::new()).is_nan());
    }

    #[test]
    fn an_address_is_hexadecimal_digits_alone() {
        assert_eq!(address("1F3C0"), Ok(0x1_F3C0));
        assert_eq!(address("ffffffff"), Ok(u32::MAX));
        for bad in ["", "+1F", "0x10", "1g", "123456789"] {
            assert_eq!(address(bad), Err(format!("{bad}: not a hexadecimal address")));
        }
    }

    #[test]
    fn a_block_code_line_reads_whole_or_not_at_all() {
        let f = ngfxe_xlat::ir::Func::default();
        let hex = ngfxe_bytes::hex::Hex(&ngfxe_xlat::wire::func_bytes(&f)).to_string();
        assert_eq!(block_code(&hex), Some(f));
        assert_eq!(block_code(&hex[1..]), None, "an odd count");
        assert_eq!(block_code(&format!("{hex}0g")), None, "a byte that is not hex");
        assert_eq!(block_code(&format!("+{}", &hex[1..])), None, "a sign");
    }
}
