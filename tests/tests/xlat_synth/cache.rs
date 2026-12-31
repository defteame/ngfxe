// SPDX-License-Identifier: MPL-2.0

//! Tests of the instruction cache and of rewritten code.

use super::*;

/// The master ticks a program word waits in the plain fetches' tests, and the range [`SynthBus`] declares waits
/// (`C55xBus::PLAIN_FETCH`).
pub(super) const WORD_WAIT: u32 = 37;

/// Two cores and their buses ([`loop_case`]).
type Pair = (Box<Lead3<SynthBus>>, Box<Lead3<SynthBus>>, SynthBus, SynthBus);

/// Two cores and buses on loop case 1, the instruction cache off and every program word waiting [`WORD_WAIT`] ticks; in
/// `repeat`, an external block repeat over the loop's first bundles, 4,001 times.
fn plain_world(repeat: bool) -> Pair {
    use ngfxe_cpu_c55x::regs::loop_ctx::{Kind, Levels};
    let (mut a, mut b, mut ba, mut bb) = loop_case(1);
    for bus in [&mut ba, &mut bb] {
        bus.cache = Some(2);
        bus.word_wait = WORD_WAIT;
    }
    for c in [&mut a, &mut b] {
        assert!(c.set_mode(ngfxe_cpu_c55x::Mode::Caen, false));
        if !repeat {
            continue;
        }
        let r = c.regs_mut();
        r.loop_ctx = Levels {
            l0: Some(Kind::External),
            l1: None,
        }
        .code()
        .unwrap();
        r.rsa[0] = synth::CODE;
        r.rea[0] = synth::CODE + 2;
        r.brc[0] = 4000;
        r.flow.ibq = [0, 0];
    }
    (a, b, ba, bb)
}

/// A translator that charges plain fetches, its budget in cycles, a check every `segment` bundles.
fn plain_translator(segment: u32) -> Dispatcher<Safe> {
    Dispatcher::new(
        Safe::new(),
        DispatchOptions {
            hot: 1,
            min_start: 1,
            front: FrontOptions {
                unit: Unit::Cycles,
                icache: true,
                bus: ngfxe_xlat_c55x::front::BusRules::PLAIN_FETCH,
                segment,
                ..FrontOptions::default()
            },
            ..DispatchOptions::default()
        },
    )
}

/// Runs `w`'s second core in `xl`'s blocks to `ticks` past its clock and its first bundle by bundle beside it, none of
/// them starting at or past the limit: the same registers, counts, clock, cache and memory after. The bundles the
/// blocks ran (one is interpreted where they ran none).
fn plain_leg(w: &mut Pair, xl: &mut Dispatcher<Safe>, ticks: u64) -> u64 {
    let (a, b, ba, bb) = w;
    let limit = b.clock().local + ticks;
    let ran = xl.run_blocks(b, bb, limit, limit);
    if ran == 0 {
        assert_eq!(a.step(ba), b.step(bb));
    }
    for _ in 0..ran {
        assert!(a.clock().local < limit, "a bundle past the limit of {ticks} ticks");
        let _ = a.step(ba);
    }
    assert!(a.regs() == b.regs() && a.instret() == b.instret());
    assert_eq!((a.cycles(), a.clock()), (b.cycles(), b.clock()));
    assert!(a.icache() == b.icache() && ba.ram == bb.ram);
    assert!(a.stopped().is_none() && b.stopped().is_none());
    ran
}

/// **A block repeat in memory that waits, the cache off** ([`ngfxe_xlat_c55x::front::BusRules::PLAIN_FETCH`]): its body's
/// fetches charged each iteration, whatever the clock's rate and the limit.
#[test]
fn a_repeat_s_plain_fetches_keep_to_every_limit() {
    let mut w = plain_world(true);
    let mut xl = plain_translator(FrontOptions::default().segment);
    let mut longest = 0;
    for (num, den) in [(18, 1), (49, 4), (1, 2), (24, 1)] {
        w.0.set_rate(num, den);
        w.1.set_rate(num, den);
        for ticks in [1, 37, 54, 55, 73, 239, 1110, 17100, 63000] {
            longest = longest.max(plain_leg(&mut w, &mut xl, ticks));
        }
    }
    assert!(longest > 100, "the longest run in blocks: {longest}");
}

/// The same with a limit of 14 cycles at a time: the bound a loop's check reserves for a fetch leaves room for blocks.
#[test]
fn a_repeat_s_plain_fetches_run_under_short_limits() {
    let mut w = plain_world(true);
    let mut xl = plain_translator(FrontOptions::default().segment);
    let mut ran = 0;
    for (num, den) in [(18, 1), (49, 4), (24, 1)] {
        w.0.set_rate(num, den);
        w.1.set_rate(num, den);
        for _ in 0..50 {
            ran += plain_leg(&mut w, &mut xl, (num * 14).div_ceil(den));
        }
    }
    assert!(ran > 240, "only {ran} bundles ran in blocks");
}

/// Straight code's plain fetches, a budget check after each: the same blocks at one clock rate after another, a
/// fractional one among them.
#[test]
fn plain_fetches_follow_the_clock_s_rate() {
    for segment in [0, 1, 8] {
        let mut w = plain_world(false);
        let mut xl = plain_translator(segment);
        for (num, den) in [(18, 1), (13, 1), (49, 4), (40, 1), (18, 1)] {
            w.0.set_rate(num, den);
            w.1.set_rate(num, den);
            let ran: u64 = [1, 37, 54, 55, 75, 80, 160, 239, 280, 421, 900, 2011, 7001]
                .into_iter()
                .map(|t| plain_leg(&mut w, &mut xl, t))
                .sum();
            assert!(ran > 50, "only {ran} bundles in blocks at {num}/{den}");
        }
    }
}

/// Instruction cache misses filled inside blocks: main, its subroutines and the interrupt service routine lie 8 KiB
/// apart on the same cache blocks, so blocks miss all along. A fill takes a line, a half block or the whole block by
/// case, its time not always whole cycles, and the budget is checked again after it. The cache's lines and counts must
/// be the interpreter's after every block and step.
#[test]
fn fetches_that_miss_the_instruction_cache_fill_inside_blocks() {
    let b = run_cache(0x7810_F111, 200, Extra::None, false, None);
    check(&b);
    let c = run_cache(0x7810_F112, 200, Extra::None, true, None);
    check(&c);
    let p = run_cache(0x7810_F113, 150, Extra::Ports, true, None);
    check(&p);
    let a = run_cache(0x7810_F114, 100, Extra::None, true, Some(Schedule::Delay(2)));
    check(&a);
    // made through the wire: the fill's option and its instruction cross it
    let w = run_away_wire(
        0x7810_F115,
        100,
        Shape::default(),
        Extra::None,
        true,
        Some(Schedule::Instant),
        600,
        true,
        true,
    );
    check(&w);
    assert_eq!(
        w.wire_differ, 0,
        "a making through the wire came to something else: {w:?}"
    );
    assert!(
        w.wire > 100 && w.fills > 100,
        "too few makings, or fills, through the wire: {w:?}"
    );
    for t in [&b, &c, &p, &a, &w] {
        assert!(t.translated_steps > 10_000, "too little ran translated: {t:?}");
    }
    assert!(
        b.fills + c.fills + p.fills + a.fills > 2_000,
        "too few misses filled in blocks: {} {} {} {}",
        b.fills,
        c.fills,
        p.fills,
        a.fills
    );
}

/// Rewrites the first instruction's constant on both buses, telling both cores, once they stand at the loop's start.
fn rewrite(a: &mut Lead3<SynthBus>, b: &mut Lead3<SynthBus>, ba: &mut SynthBus, bb: &mut SynthBus, k: u8) {
    while b.regs().pc != synth::CODE {
        let _ = a.step(ba);
        let _ = b.step(bb);
    }
    let at = synth::CODE as usize;
    for bus in [&mut *ba, &mut *bb] {
        bus.ram[at + 1] = k << 4;
    }
    a.invalidate(synth::CODE, synth::CODE + 2);
    b.invalidate(synth::CODE, synth::CODE + 2);
}

#[test]
fn rewritten_code_runs_anew_and_unchanged_bytes_come_back_untranslated() {
    let (mut a, mut b, mut ba, mut bb) = loop_case(1);
    // blocks entered at their starts only: a resume point inside a block made from the loop's second bundle would hold
    // the loop's start too, and no separate block would be needed there
    let mut xl = Dispatcher::new(
        Safe::new(),
        DispatchOptions {
            front: FrontOptions {
                resumes: false,
                ..FrontOptions::default()
            },
            ..DispatchOptions::default()
        },
    );
    lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut xl, 300).unwrap();
    let made = xl.stats.translated;
    let runs = |xl: &Dispatcher<Safe>| {
        xl.cache
            .variants()
            .filter(|v| v.pc == synth::CODE)
            .map(|v| v.runs)
            .max()
            .unwrap_or(0)
    };
    let first = runs(&xl);
    assert!(
        made > 0 && xl.stats.steps > 200,
        "the loop ran translated: {:?}",
        xl.stats
    );
    // the code changes: the block's bytes are hashed again, found changed, the block dropped and made anew
    rewrite(&mut a, &mut b, &mut ba, &mut bb, 2);
    lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut xl, 300).unwrap();
    assert!(xl.stats.dropped >= 1, "the changed block dropped: {:?}", xl.stats);
    assert!(xl.stats.translated > made, "the new bytes translated: {:?}", xl.stats);
    let made2 = xl.stats.translated;
    // the bytes come back as they were: the parked block returns whole, nothing translated
    rewrite(&mut a, &mut b, &mut ba, &mut bb, 1);
    lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut xl, 300).unwrap();
    assert!(
        xl.cache.unparked >= 1,
        "the first bytes' block taken back: {}",
        xl.cache.unparked
    );
    // the loop's block is the first one, back with its runs (a translation anew would count from 0)
    assert!(
        runs(&xl) > first,
        "the first bytes' block runs again: {} after {first}",
        runs(&xl)
    );
    let _ = made2;
}

/// A flush of the core's code (a restore, a reset) keeps the blocks: each is hashed again at its next entry and runs
/// without being translated again where its bytes are the same; bytes changed under a flush, with no write heard, drop
/// the block at its entry and the code is translated anew. A translator taken to other cores ([`Blocks::rebind`]: its
/// blocks carried into another machine) runs its blocks there the same way. Every step the interpreter's.
#[test]
fn a_flush_of_the_cores_code_keeps_the_blocks_checked_by_content() {
    let opts = DispatchOptions {
        front: FrontOptions {
            resumes: false,
            ..FrontOptions::default()
        },
        ..DispatchOptions::default()
    };
    let (mut a, mut b, mut ba, mut bb) = loop_case(1);
    let mut xl = Dispatcher::new(Safe::new(), opts);
    lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut xl, 300).unwrap();
    let (made, checked) = (xl.stats.translated, xl.stats.verified);
    assert!(
        made > 0 && xl.stats.steps > 200,
        "the loop ran translated: {:?}",
        xl.stats
    );
    // the cores' code flushed, as a restore flushes it: kept, checked, nothing translated again
    a.flush_code();
    b.flush_code();
    let steps = xl.stats.steps;
    lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut xl, 300).unwrap();
    assert_eq!(xl.stats.translated, made, "translated again: {:?}", xl.stats);
    assert!(
        xl.stats.verified > checked && xl.stats.steps > steps + 200,
        "checked by content and run: {:?}",
        xl.stats
    );
    // the bytes changed under a flush (a load of other code): the block dropped at its entry, the new bytes translated
    while b.regs().pc != synth::CODE {
        let _ = a.step(&mut ba);
        let _ = b.step(&mut bb);
    }
    let at = synth::CODE as usize;
    for bus in [&mut ba, &mut bb] {
        bus.ram[at + 1] = 2 << 4;
    }
    a.flush_code();
    b.flush_code();
    let dropped = xl.stats.dropped;
    lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut xl, 300).unwrap();
    assert!(
        xl.stats.dropped > dropped && xl.stats.translated > made,
        "the changed block dropped and made anew: {:?}",
        xl.stats
    );
    // carried to other cores of the same code: rebound, its blocks checked by content there and run where their entry
    // checks pass (a core whose instruction cache holds other lines takes variants of its own)
    let (mut a2, mut b2, mut ba2, mut bb2) = loop_case(2);
    Blocks::<SynthBus>::rebind(&mut xl);
    let (checked2, steps2, flushes2) = (xl.stats.verified, xl.stats.steps, xl.stats.flushes);
    lockstep(&mut a2, &mut b2, &mut ba2, &mut bb2, &mut xl, 300).unwrap();
    assert!(
        xl.stats.verified > checked2 && xl.stats.flushes == flushes2 + 1 && xl.stats.steps > steps2 + 200,
        "checked and run in the new cores: {:?}",
        xl.stats
    );
}

/// Other code laid under a core by another master, which only the program's own clear of its cache shows it: a block
/// made before the clear, here, off the machine's thread or through the wire, holds the code whose bytes it is checked
/// by, so that every step after the clear is the interpreter's.
#[test]
fn a_block_made_before_the_clear_holds_the_code_it_is_checked_by() {
    for (away, wire) in [(false, false), (true, false), (true, true)] {
        let exec = Scheduled::new(Safe::new(), Schedule::Delay(2));
        let exec = if wire {
            exec.through_wire(Box::new(Maker::<SynthBus>::new()))
        } else {
            exec
        };
        let mut xl = Dispatcher::new(
            exec,
            DispatchOptions {
                hot: 1,
                away,
                ..DispatchOptions::default()
            },
        );
        let (mut a, mut b, _, mut bb) = loop_case(1);
        // decoded, with no block yet
        for _ in 0..12 {
            let _ = b.step(&mut bb);
        }
        // the second instruction becomes another, and the core is not told; its blocks are made before the clear
        bb.ram[synth::CODE as usize + 3] = 2 << 4;
        for _ in 0..300 {
            if xl.try_run(&mut b, &mut bb, 100, None).unwrap_or(0) == 0 {
                let _ = b.step(&mut bb);
            }
        }
        assert!(xl.stats.translated > 0, "blocks made before the clear: {:?}", xl.stats);
        // the clear, and the interpreter's core from the same state on
        b.flush_code();
        a.restore(&b.save());
        let mut ba = bb.clone();
        let steps = xl.stats.steps;
        lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut xl, 3_000)
            .unwrap_or_else(|e| panic!("away {away}, wire {wire}, after the clear: {e}"));
        assert!(
            xl.stats.steps > steps + 2_000,
            "away {away}, wire {wire}, and run in blocks: {:?}",
            xl.stats
        );
    }
}

/// A store's records: a translator keeping records gives its blocks as bytes (another guest's reader refuses them); a
/// new translator takes them ([`Dispatcher::preload`]) and runs them on new cores, each taken in at an offers' poll,
/// compiled, and checked by content at its first entry. Every step the interpreter's.
#[test]
fn a_stores_records_run_in_a_new_translator_checked_by_content() {
    let opts = DispatchOptions {
        front: FrontOptions {
            resumes: false,
            ..FrontOptions::default()
        },
        ..DispatchOptions::default()
    };
    let (mut a, mut b, mut ba, mut bb) = loop_case(1);
    let mut xl = Dispatcher::new(Safe::new(), opts);
    xl.record(true);
    lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut xl, 300).unwrap();
    let recs = xl.records();
    assert!(
        !recs.is_empty() && recs.len() == xl.cache.len(),
        "a record a block: {} of {}",
        recs.len(),
        xl.cache.len()
    );
    let bytes = ngfxe_xlat_c55x::dispatch::records_bytes::<C55x>(&recs);
    assert!(
        ngfxe_xlat_c55x::dispatch::records_of::<ngfxe_xlat_testkit::toy::Toy>(&bytes).is_none(),
        "another guest's reader refuses them"
    );
    let back = ngfxe_xlat_c55x::dispatch::records_of::<C55x>(&bytes).expect("read back");
    assert_eq!(back, recs);
    let (mut a2, mut b2, mut ba2, mut bb2) = loop_case(1);
    let mut fresh = Dispatcher::new(Safe::new(), opts);
    fresh.record(true);
    fresh.preload(back);
    lockstep(&mut a2, &mut b2, &mut ba2, &mut bb2, &mut fresh, 300).unwrap();
    assert!(
        fresh.stats.loaded > 0 && fresh.stats.verified > 0 && fresh.stats.steps > 200,
        "taken in, checked by content and run: {:?}",
        fresh.stats
    );
    assert_eq!(
        fresh.records().len(),
        fresh.cache.len(),
        "the records go on with their blocks, and those made here are kept"
    );
}

/// Long straight code through the instruction cache, evicted every pass: thirty `ADD`s, a call of twenty more at
/// `synth::SUB` (8 KiB away, on the same cache blocks), four more and a branch back. Every pass misses main's lines
/// again and blocks fill them inside the block; run as run-ahead offers it, to random limits.
#[test]
fn long_straight_code_fills_its_misses_inside_its_blocks() {
    let cfg = RefConfig::new(RefModel::Lead3Mdp);
    let dec = Decoder::with_knobs(cfg.model, cfg.decode);
    let add = |k: u8| [0x40u8, k << 4];
    let mut main: Vec<u8> = (0..30).flat_map(|i| add(i % 15 + 1)).collect();
    let at = synth::CODE + main.len() as u32;
    // call L16 (0000100E L16), relative to the next instruction
    let call = (synth::SUB as i64 - (i64::from(at) + 3)) as u16;
    main.extend([0x08, (call >> 8) as u8, call as u8]);
    main.extend((0..4).flat_map(|i| add(i + 3)));
    // goto L16 (0000011E L16) back to main's start
    let back = (i64::from(synth::CODE) - (i64::from(synth::CODE) + main.len() as i64 + 3)) as u16;
    main.extend([0x06, (back >> 8) as u8, back as u8]);
    let mut sub: Vec<u8> = (0..20).flat_map(|i| add(i % 13 + 2)).collect();
    // return (0100100E xxxxx100)
    sub.extend([0x48, 0x04]);
    let _ = &dec;
    let mut fills = 0;
    for case in 0..6u32 {
        let mut rng = Rng::new(0x7810_CAC0 + u64::from(case));
        let mut st = synth::state(&mut rng, cfg.model, synth::CODE);
        synth::tame(&mut rng, cfg.model, &mut st, true);
        ngfxe_c55x_ref::model::status::set_flag(cfg.model, &mut st, Flag::C54cm, false);
        ngfxe_c55x_ref::model::status::set_flag(cfg.model, &mut st, Flag::Intm, true);
        let mem = synth::memory(&mut rng, cfg.model, &st);
        let ccfg = ngfxe_c55x_kit::core_config(&cfg);
        let regs = ngfxe_c55x_kit::regs_of(&st, RefModel::Lead3Mdp);
        let mut a: Box<Lead3<SynthBus>> = Box::new(Lead3::new(ccfg));
        let mut b: Box<Lead3<SynthBus>> = Box::new(Lead3::new(ccfg));
        for c in [&mut a, &mut b] {
            c.force_pc(synth::CODE);
            *c.regs_mut() = regs;
            c.regs_mut().pc = synth::CODE;
            c.set_irq_inputs(IrqInputs(0));
            ngfxe_cpu_c55x::status::set(
                ngfxe_cpu_c55x::StatusLayout::Lead3,
                c.regs_mut(),
                ngfxe_cpu_c55x::Mode::Caen,
                true,
            );
        }
        let mut ba = SynthBus::new(&mem);
        ba.cache = Some([0, 2, 3][(case % 3) as usize]);
        for (base, code) in [(synth::CODE, &main), (synth::SUB, &sub)] {
            let at = base as usize;
            ba.ram[at..at + code.len()].copy_from_slice(code);
        }
        let mut bb = ba.clone();
        let mut xl = Dispatcher::new(
            Safe::new(),
            DispatchOptions {
                chain: case % 2 == 0,
                diag_sides: true,
                keep_ir: true,
                front: FrontOptions {
                    split_guards: true,
                    unit: Unit::Cycles,
                    icache: true,
                    segment: [16, 4, 0][(case % 3) as usize],
                    ..FrontOptions::default()
                },
                ..DispatchOptions::default()
            },
        );
        let mut i = 0u64;
        while i < 6_000 {
            let limit = b.clock().local + 20 + rng.below(1_500);
            let ran = xl.run_blocks(&mut b, &mut bb, limit, limit);
            if ran > 0 {
                for _ in 0..ran {
                    assert!(
                        a.clock().local < limit,
                        "case {case} step {i}: a bundle past the run's limit"
                    );
                    let _ = a.step(&mut ba);
                }
            } else {
                assert_eq!(a.step(&mut ba), b.step(&mut bb), "case {case} step {i}");
            }
            assert!(
                a.regs() == b.regs()
                    && a.instret() == b.instret()
                    && a.cycles() == b.cycles()
                    && a.local() == b.local()
                    && a.icache() == b.icache()
                    && ba.ram == bb.ram,
                "case {case} step {i}: {:?}; cycles {}/{}; the cache's hits {}/{} misses {}/{} filled {}/{} ticks {}/{}",
                ngfxe_xlat_testkit::replay::regs_diff(b.regs(), a.regs()),
                b.cycles(),
                a.cycles(),
                b.icache().hits,
                a.icache().hits,
                b.icache().misses,
                a.icache().misses,
                b.icache().filled,
                a.icache().filled,
                b.icache().fill_ticks,
                a.icache().fill_ticks
            );
            i += ran.max(1);
        }
        println!("{}", report_of(&xl));
        if let Some(v) = xl.cache.variants().next() {
            println!(
                "block at {:06X} ({} bundles) end {}:
{}",
                v.pc,
                v.bundles,
                v.end,
                v.func.as_ref().map(ngfxe_xlat::ir::dump).unwrap_or_default()
            );
        }
        assert!(
            xl.stats.steps > 2_000,
            "case {case}: too little ran translated: {:?}",
            xl.stats
        );
        fills += xl.stats.fills;
    }
    assert!(fills > 1_000, "too few misses filled in the blocks: {fills}");
}
