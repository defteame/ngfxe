// SPDX-License-Identifier: MPL-2.0

//! An internal RAM past page 0: 80 K data words (all of page 0 and 16 K words of page 1), held to the interpreter in
//! two arrangements. Over the 64 K frame the fast path is lent the first 64 K words, and blocks reach the rest through
//! their ports or leave it to the interpreter. Over the 80 K preset ([`Ram80K`]) blocks read and write page 1 through
//! the lent bytes, and the attributes leave the window's words past the RAM to the interpreter.

use super::*;

use ngfxe_c55x_ref::model::status::set_flag;
use ngfxe_c55x_ref::shared::MachineState;

/// The words of a RAM past page 0.
const WORDS: u32 = 0x1_4000;

/// Where a case's main program lies past page 0: a program address, data word `0x1_0100` on.
pub(super) const HIGH: u32 = 0x2_0200;

/// The RAM's words past page 0, as offsets in page 1 ([`WORDS`]).
const PAST_PAGE_0: u16 = (WORDS - 0x1_0000) as u16;

/// Moves a case's data past page 0: its data pages 1 unless `page0`; the pointers' and the direct base's offsets
/// inside the RAM three times in four, else left where they fell (words past the RAM). A masked offset may land below
/// the end of the MMRs, which are on every page. A pointer's low bits stay, so a circular one stays inside its buffer.
pub(super) fn data_there(rng: &mut Rng, model: RefModel, st: &mut MachineState, page0: bool) {
    case::data_pages(model, st, u8::from(!page0));
    let (ar, cdp, dp) = (&mut st.ar, &mut st.cdp, &mut st.dp);
    for p in ar.iter_mut().chain([cdp, dp]) {
        if !rng.chance(1, 4) {
            *p &= PAST_PAGE_0 - 1;
        }
    }
}

/// Moves a case's main program to [`HIGH`]; its branches are relative, and its subroutine and interrupt service stay.
pub(super) fn code_there(mem: &mut Memory, prog: &synth::Program, st: &mut MachineState) {
    let mut main = prog.main.clone();
    main.extend_from_slice(&[0x20; 8]);
    mem.put_prog(HIGH, &main);
    st.pc = st.pc - synth::CODE + HIGH;
}

/// The RAM of the 80 K preset's cases: its window lent whole, as the machine lends a store.
const OVER_THE_PRESET: Wide = Wide {
    words: Ram80K::RAM_WORDS,
    lent: Ram80K::WINDOW_BYTES,
    whole: true,
};

/// The same RAM over the 64 K frame, its store lent whole.
const FRAME_64K: Wide = Wide {
    words: WORDS,
    lent: RAM_BYTES,
    whole: true,
};

/// `run` with the cases on this thread over an 80 K-word RAM, lent as `whole` says.
pub(super) fn over_the_ram(whole: bool, run: impl FnOnce() -> Tally) -> Tally {
    WIDE.set(Some(Wide {
        words: WORDS,
        lent: RAM_BYTES,
        whole,
    }));
    let t = run();
    WIDE.set(None);
    t
}

/// A RAM past page 0 runs as the interpreter runs it over the safe executor, half the cases with code past page 0.
/// Words past the lent bytes are read through a block's ports or, with the store lent whole, refused and left to the
/// interpreter. The counts must show blocks ran code and reached RAM there, so a suite gone quiet fails.
#[test]
fn a_ram_past_page_0_translates_exactly() {
    let mut all = Tally::default();
    for (seed, io, cyc) in [
        (0x7815_0001u64, Extra::None, false),
        (0x7815_0002, Extra::Pages, false),
        (0x7815_0003, Extra::Loops, false),
        (0x7815_0004, Extra::None, true),
        (0x7815_0005, Extra::Ports, true),
    ] {
        for whole in [false, true] {
            let t = over_the_ram(whole, || run_with(seed, 120, Shape::default(), io, cyc));
            check(&t);
            all.translated_steps += t.translated_steps;
            all.high_steps += t.high_steps;
            all.far_ram += t.far_ram;
            all.far_refused += t.far_refused;
        }
    }
    println!(
        "xlat_synth a RAM past page 0: {} steps translated, {} from code past page 0, {} RAM words read through the ports, {} refused them",
        all.translated_steps, all.high_steps, all.far_ram, all.far_refused
    );
    assert!(all.translated_steps > 40_000, "too little ran translated: {all:?}");
    assert!(all.high_steps > 10_000, "too little ran from code past page 0: {all:?}");
    assert!(all.far_ram > 100, "too little read past page 0: {all:?}");
    assert!(all.far_refused > 100, "too little refused past page 0: {all:?}");
}

/// [`a_ram_past_page_0_translates_exactly`] over the desktop executor.
#[test]
fn a_ram_past_page_0_translates_exactly_on_the_desktop() {
    use ngfxe_xlat_native::{Native, NativeOptions};
    let mut all = Tally::default();
    for (seed, io, cyc) in [
        (0x7815_0011u64, Extra::None, false),
        (0x7815_0012, Extra::Pages, true),
        (0x7815_0013, Extra::Loops, false),
    ] {
        let t = over_the_ram(seed % 2 == 0, || {
            let mut t = Tally::default();
            for k in 0..80 {
                let exec = Native::new(NativeOptions {
                    log_writes: true,
                    ..NativeOptions::default()
                })
                .unwrap();
                one_case_over::<Ram64K, _>(
                    seed,
                    k,
                    Shape::default(),
                    k % 4 == 3,
                    1_000,
                    io,
                    cyc,
                    None,
                    false,
                    None,
                    false,
                    exec,
                    &mut t,
                );
            }
            t
        });
        check(&t);
        all.translated_steps += t.translated_steps;
        all.high_steps += t.high_steps;
        all.far_ram += t.far_ram;
    }
    println!(
        "xlat_synth a RAM past page 0, the desktop's: {} steps translated, {} from code past page 0, {} RAM words read through the ports",
        all.translated_steps, all.high_steps, all.far_ram
    );
    assert!(all.translated_steps > 10_000, "too little ran translated: {all:?}");
    assert!(all.high_steps > 2_000, "too little ran from code past page 0: {all:?}");
}

/// A loop at `at`, on a tamed state, that rewrites one of its own instructions: `XOR T1, T0; MOV T0, *AR0; NOP; NOP;
/// ADD #1, AC0; B` back, `AR0` the `ADD`'s word in page `page`. T0 alternates between that word and `ADD #1, AC3`'s,
/// so the passes add to AC3 and AC0 in turn.
fn rewriting_loop(at: u32, page: u8, wide: Wide) -> (Box<Lead3<SynthBus>>, Box<Lead3<SynthBus>>, SynthBus, SynthBus) {
    let cfg = RefConfig::new(RefModel::Lead3Mdp);
    let mut rng = Rng::new(0x7815_C0DE);
    let mut st = synth::state(&mut rng, cfg.model, at);
    synth::tame(&mut rng, cfg.model, &mut st, true);
    set_flag(cfg.model, &mut st, Flag::C54cm, false);
    set_flag(cfg.model, &mut st, Flag::Arlc(0), false);
    st.pc = at;
    st.t[0] = 0x4010;
    st.t[1] = 3;
    st.ar[0] = ((at + 6) / 2) as u16;
    st.mdp05 = page;
    let mut mem = synth::memory(&mut rng, cfg.model, &st);
    mem.put_prog(
        at,
        &[0x2C, 0x54, 0xC4, 0x01, 0x20, 0x20, 0x40, 0x10, 0x4A, 0x76, 0x20, 0x20],
    );
    let ccfg = ngfxe_c55x_kit::core_config(&cfg);
    let regs = ngfxe_c55x_kit::regs_of(&st, RefModel::Lead3Mdp);
    let mut a: Box<Lead3<SynthBus>> = Box::new(Lead3::new(ccfg));
    let mut b: Box<Lead3<SynthBus>> = Box::new(Lead3::new(ccfg));
    for c in [&mut a, &mut b] {
        c.force_pc(at);
        *c.regs_mut() = regs;
        c.regs_mut().pc = at;
        c.set_irq_inputs(IrqInputs(0));
    }
    let ba = SynthBus::sized(&mem, wide);
    let bb = ba.clone();
    (a, b, ba, bb)
}

/// A loop in page 0, on a tamed state, over page 1: `MOV *AR0 << #16, AC0; MOV T0, operand; ADD #1, T0; B` back, AR0 at
/// word `0x1_0000 + read`, AR1 at `0x1_0000 + write` and `operand` its addressing byte: [`AT_AR1`] or [`AR1_DOWN`].
fn data_loop(
    read: u16,
    write: u16,
    operand: u8,
    wide: Wide,
) -> (Box<Lead3<SynthBus>>, Box<Lead3<SynthBus>>, SynthBus, SynthBus) {
    let cfg = RefConfig::new(RefModel::Lead3Mdp);
    let mut rng = Rng::new(0x7815_DA7A);
    let mut st = synth::state(&mut rng, cfg.model, synth::CODE);
    synth::tame(&mut rng, cfg.model, &mut st, true);
    set_flag(cfg.model, &mut st, Flag::C54cm, false);
    set_flag(cfg.model, &mut st, Flag::Arlc(0), false);
    set_flag(cfg.model, &mut st, Flag::Arlc(1), false);
    st.pc = synth::CODE;
    st.ar[0] = read;
    st.ar[1] = write;
    st.mdp05 = 1;
    let mut mem = synth::memory(&mut rng, cfg.model, &st);
    mem.put_prog(
        synth::CODE,
        &[0xB0, 0x01, 0xC4, operand, 0x40, 0x14, 0x4A, 0x78, 0x20, 0x20],
    );
    let ccfg = ngfxe_c55x_kit::core_config(&cfg);
    let regs = ngfxe_c55x_kit::regs_of(&st, RefModel::Lead3Mdp);
    let mut a: Box<Lead3<SynthBus>> = Box::new(Lead3::new(ccfg));
    let mut b: Box<Lead3<SynthBus>> = Box::new(Lead3::new(ccfg));
    for c in [&mut a, &mut b] {
        c.force_pc(synth::CODE);
        *c.regs_mut() = regs;
        c.regs_mut().pc = synth::CODE;
        c.set_irq_inputs(IrqInputs(0));
    }
    let ba = SynthBus::sized(&mem, wide);
    let bb = ba.clone();
    (a, b, ba, bb)
}

/// The addressing byte `*AR1`.
const AT_AR1: u8 = 0x21;
/// The addressing byte `*AR1-`.
const AR1_DOWN: u8 = 0x25;

/// The `hot: 1` dispatcher's options.
fn hot() -> DispatchOptions {
    DispatchOptions {
        hot: 1,
        ..DispatchOptions::default()
    }
}

/// Page 1 is on the fast path over the 80 K preset (blocks run the whole loop through the lent bytes) and off it over
/// the 64 K frame (nearly all of it is the interpreter's).
#[test]
fn page_1_takes_the_fast_path() {
    const STEPS: u64 = 4_000;
    let (mut a, mut b, mut ba, mut bb) = data_loop(0x1000, 0x1001, AT_AR1, OVER_THE_PRESET);
    let mut xl = Dispatcher::<_, Ram80K>::of(Safe::new(), hot());
    let preset = lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut xl, STEPS).unwrap();
    let (reads, writes) = (bb.fast_reads, bb.fast_writes);
    assert_eq!((bb.far_ram, bb.far_refused), (0, 0), "the ports were not asked");
    assert!(reads > 900 && writes > 900, "through the lent bytes: {reads}, {writes}");

    let (mut a, mut b, mut ba, mut bb) = data_loop(0x1000, 0x1001, AT_AR1, FRAME_64K);
    let mut x64 = Dispatcher::new(Safe::new(), hot());
    let frame = lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut x64, STEPS).unwrap();
    assert_eq!((bb.fast_reads, bb.fast_writes), (0, 0), "page 1 is not the frame's");
    println!(
        "xlat_synth page 1 over {STEPS} bundles: the preset ran {preset} in blocks, {reads} reads and {writes} writes through the lent bytes; \
         the 64 K frame ran {frame} in blocks, none through them"
    );
    assert!(preset >= STEPS - 8, "the preset's blocks ran the loop: {preset}");
    assert!(frame < preset, "page 1 costs the frame its blocks: {frame} of {preset}");
}

/// The fast path's pages are the geometry's, whatever a translator is asked for: a block made for a 64 K frame with a
/// page past it would alias page 0, and one made for the 80 K preset without that reach would lose words it has; past
/// page 0 every read asks its granule.
#[test]
fn the_pages_are_the_geometry_s() {
    let asked = |pages, slow_pages| DispatchOptions {
        front: FrontOptions {
            pages,
            slow_pages,
            ..FrontOptions::default()
        },
        ..DispatchOptions::default()
    };
    let of_64k = Dispatcher::new(Safe::new(), asked(2, false));
    assert_eq!((of_64k.opts.front.pages, of_64k.opts.front.slow_pages), (1, false));
    let slow_64k = Dispatcher::new(Safe::new(), asked(1, true));
    assert_eq!((slow_64k.opts.front.pages, slow_64k.opts.front.slow_pages), (1, true));
    let of_80k = Dispatcher::<_, Ram80K>::of(Safe::new(), asked(1, false));
    assert_eq!((of_80k.opts.front.pages, of_80k.opts.front.slow_pages), (2, true));
}

/// The window's words past the RAM are the interpreter's: a read and a write there reach the bus by the attribute byte
/// alone, and the lent bytes that stand for them stay as they were.
#[test]
fn the_words_past_the_ram_are_left_to_the_interpreter() {
    let (mut a, mut b, mut ba, mut bb) = data_loop(0x4100, 0x4101, AT_AR1, OVER_THE_PRESET);
    let mut xl = Dispatcher::<_, Ram80K>::of(Safe::new(), hot());
    lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut xl, 2_000).unwrap();
    assert_eq!(
        (bb.fast_reads, bb.fast_writes),
        (0, 0),
        "nothing through the lent bytes"
    );
    assert!(
        bb.reads > 100 && bb.writes > 100,
        "the interpreter's: {} {}",
        bb.reads,
        bb.writes
    );
    let past = Ram80K::RAM_WORDS as usize * 2;
    assert!(
        bb.ram[past..].iter().all(|&x| x == 0),
        "the bytes past the RAM untouched"
    );
}

/// The MMRs are on every page: a pointer walking down page 1 past word `0x60`, inside a block made while it stood
/// above them (the front end's pointer test at entry misses it), is stopped by the granule's byte alone. A block that
/// took those words for memory would write them and part from the interpreter, which writes registers.
#[test]
fn the_mmrs_of_page_1_stay_registers() {
    let (mut a, mut b, mut ba, mut bb) = data_loop(0x1000, 0x0068, AR1_DOWN, OVER_THE_PRESET);
    let first = 0x1_0050..0x1_0060;
    let before: Vec<u16> = first.clone().map(|w| bb.word(w)).collect();
    let mut xl = Dispatcher::<_, Ram80K>::of(Safe::new(), hot());
    lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut xl, 100).unwrap();
    assert!(
        b.regs().ar[1] < 0x60,
        "the pointer reached the MMRs: {:#x}",
        b.regs().ar[1]
    );
    let after: Vec<u16> = first.map(|w| bb.word(w)).collect();
    assert_eq!(after, before, "no word of the MMRs' window written as memory");
    assert!(bb.fast_writes > 0, "blocks wrote above the MMRs");
}

/// `cases` of [`a_ram_past_page_0_translates_exactly`]'s programs over the 80 K preset, on `exec`.
pub(super) fn over_the_preset<E: Executor<C55x<Ram80K>>>(
    seed: u64,
    cases: u32,
    io: Extra,
    cyc: bool,
    away: Option<Schedule>,
    cache: bool,
    exec: impl Fn() -> E,
) -> Tally {
    WIDE.set(Some(OVER_THE_PRESET));
    let mut t = Tally::default();
    for k in 0..cases {
        one_case_over::<Ram80K, _>(
            seed,
            k,
            Shape::default(),
            k % 4 == 3,
            300,
            io,
            cyc,
            away,
            away.is_some(),
            None,
            cache,
            exec(),
            &mut t,
        );
    }
    WIDE.set(None);
    t
}

/// An 80 K instance runs as the interpreter runs it over the safe executor, one set made away through the wire under
/// the preset's tag. Blocks must write page 1 through the lent bytes, and the ports refuse nothing of the RAM.
#[test]
fn an_80k_instance_translates_exactly() {
    let mut all = Tally::default();
    for (seed, io, cyc, away) in [
        (0x7815_8001u64, Extra::None, false, None),
        (0x7815_8002, Extra::Pages, false, None),
        (0x7815_8003, Extra::Loops, false, None),
        (0x7815_8004, Extra::None, true, None),
        (0x7815_8005, Extra::Ports, true, None),
        (0x7815_8006, Extra::None, false, Some(Schedule::Instant)),
    ] {
        let t = over_the_preset(seed, 160, io, cyc, away, false, Safe::new);
        check(&t);
        all.translated_steps += t.translated_steps;
        all.high_steps += t.high_steps;
        all.high_writes += t.high_writes;
        all.far_refused += t.far_refused;
        all.wire += t.wire;
        all.wire_differ += t.wire_differ;
    }
    println!(
        "xlat_synth an 80 K instance: {} steps translated, {} from code past page 0, {} words of page 1 written by blocks; {} makings through the wire",
        all.translated_steps, all.high_steps, all.high_writes, all.wire
    );
    assert!(all.translated_steps > 40_000, "too little ran translated: {all:?}");
    assert!(all.high_steps > 10_000, "too little ran from code past page 0: {all:?}");
    assert!(
        all.high_writes > 500,
        "too little written past page 0 by blocks: {all:?}"
    );
    assert_eq!(all.far_refused, 0, "the RAM's words are all lent");
    assert!(
        all.wire > 100 && all.wire_differ == 0,
        "the wire: {} {}",
        all.wire,
        all.wire_differ
    );
}

/// [`an_80k_instance_translates_exactly`] over the desktop executor, whose lowering takes the window's mask, the
/// attributes' length and the place of the instruction cache's mirror from the geometry.
#[test]
fn an_80k_instance_translates_exactly_on_the_desktop() {
    use ngfxe_xlat_native::{Native, NativeOptions};
    let native = || {
        Native::<C55x<Ram80K>>::new(NativeOptions {
            log_writes: true,
            ..NativeOptions::default()
        })
        .unwrap()
    };
    let mut all = Tally::default();
    for (seed, io, cyc, cache) in [
        (0x7815_8011u64, Extra::None, false, false),
        (0x7815_8012, Extra::Pages, true, false),
        (0x7815_8013, Extra::Loops, false, false),
        (0x7815_8014, Extra::None, true, true),
    ] {
        let t = over_the_preset(seed, 120, io, cyc, None, cache, native);
        check(&t);
        all.translated_steps += t.translated_steps;
        all.high_writes += t.high_writes;
    }
    println!(
        "xlat_synth an 80 K instance, the desktop's: {} steps translated, {} words of page 1 written by blocks",
        all.translated_steps, all.high_writes
    );
    assert!(all.translated_steps > 15_000, "too little ran translated: {all:?}");
    assert!(
        all.high_writes > 200,
        "too little written past page 0 by blocks: {all:?}"
    );
}

/// Code rewritten by its own writes ([`rewriting_loop`]), in page 0 (the control) and past it: a block that kept the
/// old instruction would part from the interpreter at once.
#[test]
fn code_past_page_0_rewritten_by_itself_translates_exactly() {
    for (at, page) in [(synth::CODE, 0u8), (HIGH, 1)] {
        let (mut a, mut b, mut ba, mut bb) = rewriting_loop(at, page, FRAME_64K);
        let (ac0, ac3) = (b.regs().ac[0], b.regs().ac[3]);
        let mut xl = Dispatcher::new(Safe::new(), hot());
        lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut xl, 4_000).unwrap();
        let runs = xl.stats().entries;
        rewriting_ran("the 64 K frame", at, (&a, &b), (ac0, ac3), runs);
    }
}

/// [`code_past_page_0_rewritten_by_itself_translates_exactly`] over the 80 K preset, where only the code pages'
/// attributes keep a block's write to page 1 off the fast path; a write that took it would leave the old instruction
/// decoded.
#[test]
fn code_rewritten_past_page_0_over_the_80k_preset_translates_exactly() {
    for (at, page) in [(synth::CODE, 0u8), (HIGH, 1)] {
        let (mut a, mut b, mut ba, mut bb) = rewriting_loop(at, page, OVER_THE_PRESET);
        let (ac0, ac3) = (b.regs().ac[0], b.regs().ac[3]);
        let mut xl = Dispatcher::<_, Ram80K>::of(Safe::new(), hot());
        lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut xl, 4_000).unwrap();
        let runs = xl.stats().entries;
        rewriting_ran("the 80 K preset", at, (&a, &b), (ac0, ac3), runs);
    }
}

/// What [`rewriting_loop`] is held to beyond the lockstep: it still runs where it began, both its instructions ran
/// (AC0 and AC3 grew), and blocks ran.
fn rewriting_ran(over: &str, at: u32, (_, b): (&Lead3<SynthBus>, &Lead3<SynthBus>), (ac0, ac3): (u64, u64), runs: u64) {
    assert_eq!(b.regs().pc & !0xFF, at & !0xFF, "the loop still runs at {at:#x}");
    let added = |now: u64, then: u64| now.wrapping_sub(then) & 0xFF_FFFF_FFFF;
    let (n0, n3) = (added(b.regs().ac[0], ac0), added(b.regs().ac[3], ac3));
    println!("xlat_synth rewritten code at {at:#x} over {over}: {runs} blocks entered, AC0 +{n0}, AC3 +{n3}");
    assert!(n0 > 300 && n3 > 300, "both instructions ran at {at:#x}: {n0}, {n3}");
    assert!(runs > 0, "no block ran at {at:#x}");
}

/// The words watched, whether a block may store the loop's word then, and whether the cores' code is flushed before.
type Watched = (&'static [(u32, u32)], Option<bool>, bool);

/// Words watched ([`Dispatcher::watch`]) over the 80 K preset, on `exec`: a block's store there is the interpreter's,
/// its loads there and its stores in other granules stay the block's.
fn watched_words<E: Executor<C55x<Ram80K>>>(exec: impl Fn() -> E) {
    const STEPS: u64 = 800;
    // `MOV *AR0 << #16, AC0; MOV T0, *AR1; ADD #1, T0; B`: the load in granule 0 of the page's word 0x1000, the store in
    // granule 2
    const LOAD: u32 = 0x1_1000;
    const STORE: u32 = 0x1_1045;
    let (mut a, mut b, mut ba, mut bb) = data_loop(0x1000, 0x1045, AT_AR1, OVER_THE_PRESET);
    let mut xl = Dispatcher::<_, Ram80K>::of(exec(), hot());
    let mut run = |xl: &mut Dispatcher<E, Ram80K>, flush: bool| {
        if flush {
            a.flush_code();
            b.flush_code();
        }
        let (reads, mut log) = (bb.fast_reads, Vec::new());
        let ran = lockstep_into(&mut a, &mut b, &mut ba, &mut bb, xl, STEPS, Some(&mut log)).unwrap();
        assert!(log.iter().all(|&w| w == STORE), "the loop stores one word");
        (ran, bb.fast_reads - reads, log.len())
    };
    // (the words, whether a block may store: `None` beside the store in its granule, where either will do)
    let cases: [Watched; 17] = [
        (&[], Some(true), false),
        (&[(STORE, 1)], Some(false), false),
        (&[(STORE, 1)], Some(false), true),
        (&[(STORE + 2, 3)], None, false),
        (&[(STORE - 0x20, 0x21)], Some(false), false),
        (&[(STORE + 0x1B, 0x40)], Some(true), false),
        (&[(LOAD, 8)], Some(true), false),
        (&[(LOAD, 0x80)], Some(false), false),
        (&[(STORE, 0)], Some(true), false),
        (&[(STORE, 1)], Some(false), true),
        // two ranges: neither, either, both, one in the other, and the one that held the store gone
        (&[(LOAD, 8), (STORE + 0x1B, 8)], Some(true), false),
        (&[(LOAD, 8), (STORE, 1)], Some(false), false),
        (&[(STORE, 1), (LOAD, 8)], Some(false), true),
        (&[(STORE, 1), (LOAD, 0x80)], Some(false), false),
        (&[(STORE, 1), (STORE, 0)], Some(false), false),
        (&[(LOAD, 8), (LOAD, 0x20)], Some(true), false),
        (&[], Some(true), true),
    ];
    for (words, stores, flush) in cases {
        assert!(xl.watch(words), "in the window: {words:x?}");
        let (ran, reads, n) = run(&mut xl, flush);
        println!("xlat_synth watched {words:x?}: {ran} of {STEPS} bundles in blocks, {reads} loads and {n} stores");
        assert!(reads >= 190, "the loads stay the blocks' with {words:x?}: {reads}");
        match stores {
            Some(true) => assert!(
                n >= 190 && ran >= STEPS - 20,
                "the blocks' stores with {words:x?}: {n}, {ran}"
            ),
            Some(false) => assert_eq!(n, 0, "a block stored to a word watched: {words:x?}"),
            None => {}
        }
    }
    assert_eq!(
        xl.cache.dropped_useless,
        0,
        "a block dropped for the words' sake: {:?}",
        xl.stats()
    );
    let past = (Ram80K::WINDOW_WORDS - 1, 2);
    assert!(
        !xl.watch(&[past]) && !xl.watch(&[(STORE, 1), past]),
        "a word past the window"
    );
}

/// Stores of a repeat into words watched, the words changed between runs: `RPT #15; MOV T0, *AR1+; ADD #1, T0; B`, AR1
/// up the page, the words anywhere near it (or none), a flush of the cores' code now and then.
fn watched_in_a_repeat<E: Executor<C55x<Ram80K>>>(exec: E) {
    /// The addressing byte `*AR1+`.
    const AR1_UP: u8 = 0x23;
    let (mut a, mut b, mut ba, mut bb) = data_loop(0x1000, 0x1000, AR1_UP, OVER_THE_PRESET);
    let at = synth::CODE as usize;
    for bus in [&mut ba, &mut bb] {
        bus.ram[at..at + 2].copy_from_slice(&[0x4C, 15]);
    }
    let mut xl = Dispatcher::<_, Ram80K>::of(exec, hot());
    let mut rng = Rng::new(0x7815_3A7C);
    let (mut stored, mut met) = (0, 0);
    for _ in 0..400 {
        if b.regs().ar[1] > 0x3000 {
            a.regs_mut().ar[1] = 0x1000;
            b.regs_mut().ar[1] = 0x1000;
        }
        if rng.chance(1, 16) {
            a.flush_code();
            b.flush_code();
        }
        let from = 0x1_0000 + u32::from(b.regs().ar[1]);
        let words: Vec<_> = (0..rng.below(3))
            .map(|_| (from + rng.below(96) as u32, rng.below(80) as u32))
            .collect();
        assert!(xl.watch(&words));
        let steps = 1 + rng.below(120);
        let mut log = Vec::new();
        lockstep_into(&mut a, &mut b, &mut ba, &mut bb, &mut xl, steps, Some(&mut log)).unwrap();
        assert!(
            log.iter()
                .all(|w| words.iter().all(|&(lo, n)| !(lo..lo + n).contains(w))),
            "a block stored to {words:x?}: {log:x?}"
        );
        stored += log.len();
        let to = 0x1_0000 + u32::from(b.regs().ar[1]);
        met += words.iter().filter(|w| w.0 < to && w.1 != 0).count();
    }
    println!("xlat_synth watched in a repeat: {stored} words stored by blocks, {met} ranges met");
    assert!(stored > 5_000 && met > 60, "too little met: {stored}, {met}");
}

/// [`watched_words`] and [`watched_in_a_repeat`] over the safe executor and the desktop's.
#[test]
fn a_store_to_watched_words_is_the_interpreters() {
    use ngfxe_xlat_native::{Native, NativeOptions};
    let native = || {
        Native::<C55x<Ram80K>>::new(NativeOptions {
            log_writes: true,
            ..NativeOptions::default()
        })
        .unwrap()
    };
    watched_words(Safe::new);
    watched_words(native);
    watched_in_a_repeat(Safe::new());
    watched_in_a_repeat(native());
}

/// Watched words in a code page: the page stays code's when they are watched no more, so code rewritten there by its own
/// writes ([`rewriting_loop`]) is never run stale.
#[test]
fn watched_words_leave_the_code_pages_marked() {
    for (at, page) in [(synth::CODE, 0u8), (HIGH, 1)] {
        let (mut a, mut b, mut ba, mut bb) = rewriting_loop(at, page, OVER_THE_PRESET);
        let (ac0, ac3) = (b.regs().ac[0], b.regs().ac[3]);
        let mut xl = Dispatcher::<_, Ram80K>::of(Safe::new(), hot());
        for k in 0..40 {
            // over the loop's words, beside them in their page, or none
            let (over, beside) = ((at / 2, 8), (at / 2 + 0x20, 8));
            let words: [&[_]; 6] = [&[over], &[], &[beside], &[], &[beside, over], &[over]];
            assert!(xl.watch(words[k % 6]));
            lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut xl, 100).unwrap();
        }
        let runs = xl.stats().entries;
        rewriting_ran("the 80 K preset, words watched", at, (&a, &b), (ac0, ac3), runs);
    }
}
