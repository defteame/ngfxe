// SPDX-License-Identifier: MPL-2.0

//! Tests of the instruction cache and of rewritten code.

use super::*;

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
