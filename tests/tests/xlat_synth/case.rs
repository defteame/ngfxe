// SPDX-License-Identifier: MPL-2.0

//! A case: its translator, its run on both cores in lockstep (`one_case_over`), the runs over seeds and shapes, and
//! the tally's check.
//!
//! Knobs, all unset by default:
//! - `NGFXE_XLAT_SYNTH_CASE=k`: run case `k` of each run alone and print its blocks and steps (for debugging).
//! - `NGFXE_XLAT_SYNTH_SCALE=n`: run `n` times the cases (a heavier run, by hand).
//! - `NGFXE_XLAT_SYNTH_ROWS`: set (not `0`), each run also prints every instruction row its blocks held, with its
//!   syntax.

use super::*;

/// [`one_case`]'s translator: `exec` under `away`'s schedule, through the wire when `wire`, with the case's options. A
/// separate frame keeps its parts off the case's, under clippy's stack-size threshold.
fn case_translator<R: Geometry, E: Executor<C55x<R>>>(
    k: u32,
    away: Option<Schedule>,
    wire: bool,
    cache: bool,
    cyc: bool,
    exec: E,
) -> Dispatcher<Scheduled<C55x<R>, E>, R> {
    let exec = Scheduled::new(exec, away.unwrap_or(Schedule::Instant));
    // through the wire, one round a making in odd cases (the browser's second worker's way)
    let exec = match (wire, k % 2) {
        (false, _) => exec,
        (true, 0) => exec.through_wire(Box::new(Maker::<SynthBus>::new())),
        (true, _) => exec.through_wire(Box::new(Maker::<SynthBus>::new())).one_round(),
    };
    let o = DispatchOptions {
        hot: 1,
        away: away.is_some(),
        chain: k.is_multiple_of(2),
        keep_ir: verbose(),
        front: FrontOptions {
            io: if k % 4 == 1 { IoMode::FirstBundle } else { IoMode::Any },
            // the budget's segments: the default, short ones, every bundle, the whole block
            segment: [16, 2, 1, 0][(k / 4 % 4) as usize],
            unit: if cyc { Unit::Cycles } else { Unit::Bundles },
            // blocks entered at their resume points, and only at their starts
            resumes: !k.is_multiple_of(3),
            icache: cache,
            // the recheck ends checked in the block in half the cases
            link_rechecks: k / 3 % 2 == 1,
            ..FrontOptions::default()
        },
        ..DispatchOptions::default()
    };
    Dispatcher::of(exec, chain_opts(o))
}

/// One case over the safe executor: its program, state and memory (the program differential's draw) and its inputs'
/// schedule; both cores run and compared.
#[allow(clippy::too_many_arguments)]
pub(super) fn one_case(
    seed: u64,
    k: u32,
    shape: Shape,
    page0: bool,
    steps: u32,
    io: Extra,
    cyc: bool,
    away: Option<Schedule>,
    wire: bool,
    warm: Option<&[u8]>,
    cache: bool,
    t: &mut Tally,
) {
    one_case_over::<Ram64K, _>(
        seed,
        k,
        shape,
        page0,
        steps,
        io,
        cyc,
        away,
        wire,
        warm,
        cache,
        Safe::new(),
        t,
    );
}

/// [`one_case`] over `exec`, such as the desktop executor with its options.
#[allow(clippy::too_many_arguments)]
pub(super) fn one_case_over<R: Geometry, E: Executor<C55x<R>>>(
    seed: u64,
    k: u32,
    shape: Shape,
    page0: bool,
    steps: u32,
    io: Extra,
    cyc: bool,
    away: Option<Schedule>,
    wire: bool,
    warm: Option<&[u8]>,
    cache: bool,
    exec: E,
    t: &mut Tally,
) {
    let cfg = model_config();
    let dec = Decoder::with_knobs(cfg.model, cfg.decode);
    let cs = case_seed(seed, &[0x71A7, u64::from(k)]);
    let mut rng = Rng::new(cs);
    // the filters' cases with C54CM off alone: revision 2's blocks run under no other
    let c54 = rng.chance(1, 4) && !matches!(io, Extra::Filters | Extra::Rings | Extra::Pairs);
    let prog = synth::program_shaped(&mut rng, &dec, cfg.model, 6, !c54, shape);
    // where the program starts when not at its first byte ([`call_main`]'s return site)
    let mut start = None;
    let prog = match io {
        Extra::Ports => synth::Program {
            main: port_main(&mut rng, &dec, cfg.model, shape.coverage),
            ..prog
        },
        Extra::Pages => synth::Program {
            main: page_main(&mut rng, &dec, cfg.model),
            ..prog
        },
        Extra::Loops => synth::Program {
            main: loop_main(&mut rng, &dec, cfg.model),
            ..prog
        },
        Extra::Flags => synth::Program {
            main: flag_main(&mut rng, &dec, cfg.model),
            ..prog
        },
        Extra::Calls => {
            let (main, at, sub) = call_main(&mut rng, &dec, cfg.model);
            start = Some(at);
            synth::Program { main, sub, ..prog }
        }
        Extra::Filters | Extra::Rings => synth::Program {
            main: filter_main(&mut rng, &dec, cfg.model, io == Extra::Rings),
            ..prog
        },
        Extra::Extended => synth::Program {
            main: xreg_main(&mut rng, &dec, cfg.model),
            ..prog
        },
        Extra::Pairs => synth::Program {
            main: pair_main(&mut rng, &dec, cfg.model),
            ..prog
        },
        Extra::None => prog,
    };
    let mut st = synth::state(&mut rng, cfg.model, synth::CODE);
    synth::tame(&mut rng, cfg.model, &mut st, !c54);
    ngfxe_c55x_ref::model::status::set_flag(cfg.model, &mut st, Flag::C54cm, c54);
    st.stack_mode = (k % 3) as u8;
    if shape.intm_sections {
        ngfxe_c55x_ref::model::status::set_flag(cfg.model, &mut st, Flag::Intm, false);
        st.ier = [0xFFFC, 0x07FF];
    }
    if page0 {
        // the translator's fast path is the internal RAM's page 0
        data_pages(cfg.model, &mut st, 0);
    }
    if io == Extra::Loops {
        // the fast path's page; pointers near the MMRs' end, a buffer's start low (the check before a loop meets the
        // MMRs, a slow range, the program's code)
        data_pages(cfg.model, &mut st, 0);
        for n in 0..8 {
            if rng.chance(1, 2) {
                st.ar[n] = 0x40 + rng.below(0x60) as u16;
            }
        }
        for b in &mut st.bsa {
            if rng.chance(1, 2) {
                *b = rng.below(0x80) as u16;
            }
        }
    }
    if io == Extra::Rings {
        rings(&mut rng, cfg.model, &mut st);
    }
    if matches!(io, Extra::Flags | Extra::Filters | Extra::Rings) {
        // every D-unit mode either way (blocks specialised to the modes they meet)
        for f in [
            Flag::Satd,
            Flag::M40,
            Flag::Sxmd,
            Flag::Frct,
            Flag::Rdm,
            Flag::Smul,
            Flag::C16,
            Flag::Sata,
            Flag::Sst,
        ] {
            ngfxe_c55x_ref::model::status::set_flag(cfg.model, &mut st, f, rng.chance(1, 2));
        }
    }
    if let Some(at) = start {
        st.pc = synth::CODE + at;
    }
    let wide = WIDE.get();
    if wide.is_some() {
        wide::data_there(&mut rng, cfg.model, &mut st, page0);
    }
    let mut mem = synth::memory(&mut rng, cfg.model, &st);
    synth::place(&mut mem, &prog);
    // a core that runs a vector's slot (bytes 4-7): the interrupt's index by mmap(), as the 6230's two operating systems
    // have it (`MOV #v, mmap(@7Fh)`), and in one case of five the memory's random bytes
    if core_facts().vector_slot == ngfxe_cpu_c55x::VectorSlot::Executed && !k.is_multiple_of(5) {
        for v in 0..32u32 {
            mem.put_prog(
                (u32::from(synth::VEC_PTR) << 8) + v * 8 + 4,
                &[0xE6, 0xFE, v as u8, 0x98],
            );
        }
    }
    if wide.is_some() && k % 4 >= 2 {
        wide::code_there(&mut mem, &prog, &mut st);
    }
    // the inputs: a request now and then, held a few boundaries
    let mut sched = Vec::with_capacity(steps as usize);
    let mut lines = 0u64;
    for _ in 0..steps {
        if rng.chance(1, 16) {
            lines = if rng.chance(1, 2) {
                0
            } else {
                1u64 << (2 + rng.below(22))
            };
        }
        sched.push(lines);
    }
    // a budget in cycles: the inputs change at cycle counts instead (every 1 to 120 cycles), each block's budget the
    // cycles to the next change; the interpreter's run stops before a bundle that starts at or past it
    let mut csched: Vec<(u64, u64)> = Vec::new();
    if cyc {
        let (mut at, mut l) = (0u64, 0u64);
        // through the cache, fills make bundles dearer: a longer schedule, so a budget never runs unbounded
        let per = if cache { 96 } else { 8 };
        while at < u64::from(steps) * per {
            at += 1 + rng.below(120);
            if rng.chance(1, 2) {
                l = if rng.chance(1, 2) {
                    0
                } else {
                    1u64 << (2 + rng.below(22))
                };
            }
            csched.push((at, l));
        }
    }
    let mut horizon = vec![steps; steps as usize];
    let mut next = steps;
    for i in (0..steps as usize).rev() {
        horizon[i] = next;
        if i == 0 || sched[i] != sched[i - 1] {
            next = i as u32;
        }
    }
    let ccfg = ngfxe_c55x_kit::core_config(&cfg);
    let regs = ngfxe_c55x_kit::regs_of(&st, cfg.model);
    let mut a: Box<Lead3<SynthBus>> = Box::new(Lead3::new(ccfg));
    let mut b: Box<Lead3<SynthBus>> = Box::new(Lead3::new(ccfg));
    for c in [&mut a, &mut b] {
        c.force_pc(st.pc);
        *c.regs_mut() = regs;
        if cache {
            // CAEN: the code through the instruction cache
            ngfxe_cpu_c55x::status::set(ccfg.status, c.regs_mut(), ngfxe_cpu_c55x::Mode::Caen, true);
        }
    }
    let mut ba = wide.map_or_else(|| SynthBus::new(&mem), |w| SynthBus::sized(&mem, w));
    if cache {
        // a fill a line, a half block or the whole block
        ba.cache = Some([0, 2, 3][(k % 3) as usize]);
    }
    let mut bb = ba.clone();
    // the blocks made on this thread, their code at once, or made away (from copies, by the schedule's executor) and
    // released on `away`'s schedule
    let mut xl = case_translator(k, away, wire, cache, cyc, exec);
    if io == Extra::Loops && rng.chance(1, 2) {
        // a slow range: every access there the interpreter's, a loop over it its slow version
        let lo = 0x40 + rng.below(0x200) as u32;
        xl.mark_slow(lo, lo + 1 + rng.below(96) as u32);
    }
    // a warm start: an earlier run's profile, its entries made ahead where the executor makes away
    if let Some(p) = warm
        && Blocks::<SynthBus>::warm_from(&mut xl, p)
    {
        t.warm_starts += 1;
    }
    let mut log = Vec::new();
    let mut i = 0usize;
    let mut set = u64::MAX;
    t.cases += 1;
    let c0 = b.cycles();
    while i < steps as usize {
        let (want, budget, limit) = if cyc {
            let now = b.cycles() - c0;
            let at = csched.partition_point(|&(c, _)| c <= now);
            let lines = if at == 0 { 0 } else { csched[at - 1].1 };
            let next = csched.get(at).map_or(u64::MAX / 2, |x| x.0);
            (lines, next - now, Some(next))
        } else {
            (sched[i], u64::from(horizon[i]) - i as u64, None)
        };
        if want != set {
            set = want;
            a.set_irq_inputs(IrqInputs(set));
            b.set_irq_inputs(IrqInputs(set));
        }
        let pc0 = b.regs().pc;
        let ran = xl.try_run(&mut b, &mut bb, budget, Some(&mut log)).unwrap_or(0);
        if verbose() && ran > 0 {
            println!(
                "step {i}: a block run from {pc0:06X}, {ran} step(s), budget {budget}, pc now {:06X}",
                b.regs().pc
            );
        }
        let n = if ran > 0 {
            t.blocks += 1;
            t.translated_steps += ran;
            if pc0 >= wide::HIGH {
                t.high_steps += ran;
            }
            for _ in 0..ran {
                if let Some(lim) = limit
                    && a.cycles() - c0 >= lim
                {
                    t.mismatches.push(format!(
                        "case {k} seed {cs:#x} step {i}: a block ran a bundle that starts at cycle {} of a budget to {lim}",
                        a.cycles() - c0
                    ));
                    return;
                }
                let pc = a.regs().pc;
                let _ = a.step(&mut ba);
                if verbose() {
                    let r = a.regs();
                    println!(
                        "  interpreter: {pc:06X} -> {:06X} ran {:?} lc {:02X} brc0 {} rsa {:06X} rea {:06X} instret {} stop {:?}",
                        r.pc,
                        a.last().bundle,
                        r.loop_ctx,
                        r.brc[0],
                        r.rsa[0],
                        r.rea[0],
                        a.instret(),
                        a.stopped()
                    );
                }
            }
            ran as usize
        } else {
            let sa = a.step(&mut ba);
            let sb = b.step(&mut bb);
            if sa != sb {
                t.mismatches
                    .push(format!("seed {cs:#x} step {i}: outcomes {sa:?} / {sb:?}"));
                return;
            }
            if sa == Step::Stopped {
                if a.stopped() != b.stopped() {
                    t.mismatches.push(format!(
                        "seed {cs:#x} step {i}: stops {:?} / {:?}",
                        a.stopped(),
                        b.stopped()
                    ));
                }
                t.steps += i as u64 + 1;
                return;
            }
            1
        };
        // every word either side wrote since the last comparison
        if let Some(w) = wide {
            let high = 0x1_0000..w.words;
            t.high_writes += log.iter().filter(|x| high.contains(x)).count() as u64;
        }
        let mut words: Vec<u32> = std::mem::take(&mut log);
        words.append(&mut ba.log);
        words.append(&mut bb.log);
        let bad: Vec<u32> = words.iter().copied().filter(|&w| ba.word(w) != bb.word(w)).collect();
        let io_same = ba.mem.1 == bb.mem.1;
        t.ports += ba.mem.1.len() as u64;
        t.ports_translated += core::mem::take(&mut bb.mem.2);
        if a.regs() != b.regs()
            || a.instret() != b.instret()
            || a.cycles() != b.cycles()
            || a.local() != b.local()
            || a.tripwires() != b.tripwires()
            || a.icache() != b.icache()
            || !bad.is_empty()
            || !io_same
            || (ba.reads, ba.writes) != (bb.reads, bb.writes)
        {
            if verbose() {
                for v in xl.cache.variants() {
                    println!(
                        "block at {:06X} ({} bundles, rows {:?}):
{}",
                        v.pc,
                        v.bundles,
                        v.rows
                            .iter()
                            .map(|r| ngfxe_isa_c55x::table::ROWS[usize::from(*r)].syntax)
                            .collect::<Vec<_>>(),
                        v.func.as_ref().map(ngfxe_xlat::ir::dump).unwrap_or_default()
                    );
                }
            }
            let (ca, cb) = (a.icache(), b.icache());
            t.mismatches.push(format!(
                "case {k} seed {cs:#x} step {i} ({}): {:?}; instret {}/{} cycles {}/{} local {}/{}; the cache's lines {}/{} (same {}) hits {}/{} misses {}/{} filled {}/{} ticks {}/{}; tripwires {:?} / {:?}; words {bad:x?}; ports {:x?} / {:x?}; data reads {}/{} writes {}/{}",
                if ran > 0 { "after a block" } else { "after a step" },
                ngfxe_xlat_testkit::replay::regs_diff(b.regs(), a.regs()),
                b.instret(),
                a.instret(),
                b.cycles(),
                a.cycles(),
                b.local(),
                a.local(),
                cb.valid_lines(),
                ca.valid_lines(),
                cb.blocks() == ca.blocks(),
                cb.hits,
                ca.hits,
                cb.misses,
                ca.misses,
                cb.filled,
                ca.filled,
                cb.fill_ticks,
                ca.fill_ticks,
                b.tripwires(),
                a.tripwires(),
                bb.mem.1,
                ba.mem.1,
                bb.reads,
                ba.reads,
                bb.writes,
                ba.writes
            ));
            return;
        }
        ba.mem.1.clear();
        bb.mem.1.clear();
        i += n;
    }
    // the cache's first variant named as any other: its reference is never the frame's "none"
    if let Some(r) = xl.cache.at_slot(0)
        && r.bits() == 0
    {
        t.mismatches.push(format!(
            "case {k} seed {cs:#x}: the cache's first variant's reference is 0, the frame's \"no block\""
        ));
    }
    t.steps += u64::from(steps);
    t.far_ram += bb.far_ram;
    t.far_refused += bb.far_refused;
    t.fast_reads += bb.fast_reads;
    t.fast_writes += bb.fast_writes;
    t.lookups += xl.stats.lookups;
    t.hops += xl.stats.hops;
    t.side_follows += xl.stats.side_follows;
    t.useless += xl.cache.dropped_useless;
    // the generation starts at 1
    t.generations += xl.frame.head.link_gen.saturating_sub(1);
    t.resumed += xl.stats.resumed;
    t.made_away += xl.stats.made_away;
    t.rounds += xl.stats.rounds;
    t.wire += xl.exec.stats().wire;
    t.wire_differ += xl.exec.stats().wire_differ;
    t.warm_ahead += xl.stats.warm_ahead;
    t.profile = Blocks::<SynthBus>::profile(&xl);
    t.fills += xl.stats.fills;
    t.misses += a.icache().misses;
    t.rows.extend(xl.cache.variants().flat_map(|v| v.rows.iter().copied()));
}

/// Puts every data page of `st` at `page`: the page registers of its model.
pub(super) fn data_pages(model: RefModel, st: &mut ngfxe_c55x_ref::shared::MachineState, page: u8) {
    match model {
        RefModel::Rev2 => {
            st.arh = [page; 8];
            st.cdph = page;
        }
        RefModel::Lead3Mdp => {
            st.mdp05 = page;
            st.mdp67 = page;
        }
    }
    st.dph = page;
}

/// The case `NGFXE_XLAT_SYNTH_CASE` names, to run alone.
pub(super) fn only_case() -> Option<u32> {
    std::env::var("NGFXE_XLAT_SYNTH_CASE").ok().and_then(|v| v.parse().ok())
}

/// How many times its cases a run takes (`NGFXE_XLAT_SYNTH_SCALE`), once where nothing is said.
pub(super) fn scale() -> u32 {
    std::env::var("NGFXE_XLAT_SYNTH_SCALE")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1)
}

/// Whether `NGFXE_XLAT_SYNTH_CASE` is set: the case's blocks and steps are printed.
fn verbose() -> bool {
    std::env::var_os("NGFXE_XLAT_SYNTH_CASE").is_some()
}

pub(super) fn run(seed: u64, cases: u32, shape: Shape) -> Tally {
    run_io(seed, cases, shape, Extra::None)
}

/// `o`, chained with in-code links where [`CHAINS`] is set.
fn chain_opts(o: DispatchOptions) -> DispatchOptions {
    if !CHAINS.with(core::cell::Cell::get) {
        return o;
    }
    DispatchOptions {
        chain: true,
        links_in_code: true,
        ..o
    }
}

pub(super) fn run_io(seed: u64, cases: u32, shape: Shape, io: Extra) -> Tally {
    run_with(seed, cases, shape, io, false)
}

pub(super) fn run_with(seed: u64, cases: u32, shape: Shape, io: Extra, cyc: bool) -> Tally {
    run_away(seed, cases, shape, io, cyc, None, 300)
}

/// [`run_away`] with the instruction cache on.
pub(super) fn run_cache(seed: u64, cases: u32, io: Extra, cyc: bool, away: Option<Schedule>) -> Tally {
    run_away_wire(seed, cases, Shape::default(), io, cyc, away, 600, false, true)
}

/// [`run_with`], the blocks made away on `away`'s schedule when given, each case `steps` long.
pub(super) fn run_away(
    seed: u64,
    cases: u32,
    shape: Shape,
    io: Extra,
    cyc: bool,
    away: Option<Schedule>,
    steps: u32,
) -> Tally {
    run_away_wire(seed, cases, shape, io, cyc, away, steps, false, false)
}

/// [`run_away`], with the makings through the wire when `wire` (as the browser's second worker makes them) and the
/// code fetched through the instruction cache when `cache`.
#[allow(clippy::too_many_arguments)]
pub(super) fn run_away_wire(
    seed: u64,
    cases: u32,
    shape: Shape,
    io: Extra,
    cyc: bool,
    away: Option<Schedule>,
    steps: u32,
    wire: bool,
    cache: bool,
) -> Tally {
    let cases = cases * scale();
    let mut t = Tally::default();
    let only = only_case();
    for k in 0..cases {
        if only.is_some_and(|o| o != k) {
            continue;
        }
        one_case(
            seed,
            k,
            shape,
            k % 2 == 1,
            steps,
            io,
            cyc,
            away,
            wire,
            None,
            cache,
            &mut t,
        );
    }
    println!(
        "xlat_synth: {} cases, {} steps, {} run translated in {} block runs ({} entries at a resume point), {} port accesses ({} bus accesses by blocks: ports and other pages), {} rows translated, {} of the cache's misses filled in blocks ({} in all); {} mismatches",
        t.cases,
        t.steps,
        t.translated_steps,
        t.blocks,
        t.resumed,
        t.ports,
        t.ports_translated,
        t.rows.len(),
        t.fills,
        t.misses,
        t.mismatches.len()
    );
    if ngfxe_host::roots::flag("NGFXE_XLAT_SYNTH_ROWS") {
        for r in &t.rows {
            println!("  row {r}: {}", ngfxe_isa_c55x::table::ROWS[usize::from(*r)].syntax);
        }
    }
    t
}

pub(super) fn check(t: &Tally) {
    assert!(
        t.mismatches.is_empty(),
        "the translator disagreed with the interpreter:\n{}",
        t.mismatches.iter().take(8).cloned().collect::<Vec<_>>().join("\n")
    );
}
