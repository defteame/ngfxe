// SPDX-License-Identifier: MPL-2.0

//! **Revision 2's core model** (`ngfxe_cpu_c55x::Config::rev2`: a page for each pointer, its own status words' layout and
//! INTM window) against the interpreter: the suite's kinds of programs over again on cores of that model, with filters
//! ([`filter_main`]) and the extended registers' rows ([`xreg_main`]), a sweep of the MMRs, and the switch between
//! models, which a dispatcher with blocks refuses. No instruction cache: the model's cores here have none.

use super::copr::{CoprCase, CoprTally, copr_case, copr_run, held};
use super::*;

use ngfxe_cpu_c55x::{Mode, StatusLayout};
use ngfxe_xlat_native::{Native, NativeOptions};

/// Runs `f` with this thread's cases on cores of revision 2.
pub(super) fn rev2<T>(f: impl FnOnce() -> T) -> T {
    MODEL.set(RefModel::Rev2);
    let t = f();
    MODEL.set(RefModel::Lead3Mdp);
    t
}

/// The shape of the bundle kinds' programs (`exact`'s), its critical sections too.
const KINDS: Shape = Shape {
    soft_dual: false,
    nesting: true,
    intm_sections: true,
    coverage: true,
    xcc_after: false,
};

/// What the runs add up to, printed; every one of them exact.
fn sum(what: &str, runs: impl IntoIterator<Item = Tally>) -> Tally {
    let mut all = Tally::default();
    for t in runs {
        check(&t);
        all.cases += t.cases;
        all.steps += t.steps;
        all.translated_steps += t.translated_steps;
        all.blocks += t.blocks;
        all.resumed += t.resumed;
        all.hops += t.hops;
        all.wire += t.wire;
        all.wire_differ += t.wire_differ;
        all.made_away += t.made_away;
        all.ports_translated += t.ports_translated;
        all.far_ram += t.far_ram;
        all.high_steps += t.high_steps;
        all.rows.extend(t.rows);
    }
    println!(
        "xlat_synth rev2 {what}: {} cases, {} steps, {} run translated in {} block runs, {} rows translated",
        all.cases,
        all.steps,
        all.translated_steps,
        all.blocks,
        all.rows.len()
    );
    all
}

/// The syntaxes of the rows `t`'s blocks held.
fn syntaxes(t: &Tally) -> std::collections::BTreeSet<&'static str> {
    t.rows
        .iter()
        .map(|r| ngfxe_isa_c55x::table::ROWS[usize::from(*r)].syntax)
        .collect()
}

#[test]
fn programs_run_as_interpreted() {
    let t = rev2(|| {
        sum(
            "programs",
            [
                run(0x7829_0001, 400, Shape::default()),
                run_with(0x7829_0002, 200, Shape::default(), Extra::None, true),
                run(0x7829_0003, 300, KINDS),
                run_with(0x7829_0004, 200, KINDS, Extra::Ports, true),
                run_io(0x7829_0005, 200, Shape::default(), Extra::Ports),
                run_io(0x7829_0006, 200, Shape::default(), Extra::Flags),
                run_io(0x7829_0007, 200, Shape::default(), Extra::Calls),
            ],
        )
    });
    assert!(t.translated_steps > 60_000, "too little ran translated: {t:?}");
    assert!(t.ports_translated > 200, "too few port accesses in blocks: {t:?}");
}

/// Soft-dual packets and the other paired execute-conditionally head, which revision 2's decoder takes or refuses as the
/// interpreter does.
#[test]
fn packets_run_as_interpreted() {
    let shape = |soft_dual, xcc_after| Shape {
        soft_dual,
        nesting: false,
        intm_sections: false,
        coverage: false,
        xcc_after,
    };
    rev2(|| {
        sum(
            "packets",
            [
                run(0x7829_0011, 300, shape(true, false)),
                run(0x7829_0012, 300, shape(false, true)),
            ],
        )
    });
}

/// TI's extensions for image and video (`copr`), which an application engine's DSP has: every operation in blocks as the
/// interpreter makes it, in both executors.
#[test]
fn the_extensions_run_in_blocks_as_interpreted() {
    let case = |toy| CoprCase {
        toy,
        none: false,
        steps: 1_500,
    };
    rev2(|| {
        held("revision 2, the extensions", &copr_run(0x7829_0031, 160, case(false)));
        held(
            "revision 2, a test coprocessor",
            &copr_run(0x7829_0032, 160, case(true)),
        );
        let mut t = CoprTally::default();
        for k in 0..120 {
            let exec = Native::new(NativeOptions {
                log_writes: true,
                ..NativeOptions::default()
            })
            .unwrap();
            copr_case(0x7829_0033, k, case(k % 2 == 1), exec, &mut t);
        }
        held("revision 2, the desktop executor", &t);
    });
}

/// The filters: nearly every bundle in blocks, the multiply-accumulates' rows among them.
#[test]
fn filters_run_in_blocks_as_interpreted() {
    let t = rev2(|| {
        sum(
            "filters",
            [
                run_away(0x7829_0021, 400, Shape::default(), Extra::Filters, false, None, 2_000),
                run_away(0x7829_0022, 400, Shape::default(), Extra::Filters, true, None, 2_000),
            ],
        )
    });
    let rows = syntaxes(&t);
    for want in [
        "MAC",
        "MACM[r:R]Z",
        "MPY",
        "MAS",
        "SQA",
        "SQR",
        "FIRSADD",
        "LMS",
        "SQDST",
    ] {
        assert!(
            rows.iter().any(|r| r.starts_with(want)),
            "no block held {want}: {rows:?}"
        );
    }
    assert!(t.translated_steps > 250_000, "too little ran translated: {t:?}");
}

/// Circular buffers by the rules the programs of revision 2 need (the delta register's `R2-CIRC-INDEX`, `R2-CIRC-STEP`,
/// `R2-CIRC-ZERO`, `R2-REV-CIRC`, `R2-DUAL-ONE-MOD`): an index past the buffer, a step longer than it, no words in it,
/// a bit-reversed move, one pointer moved alike by two operands.
#[test]
fn rings_run_as_interpreted() {
    let t = rev2(|| {
        sum(
            "rings",
            [
                run_away(0x7829_0071, 1200, Shape::default(), Extra::Rings, false, None, 600),
                run_away(0x7829_0072, 1200, Shape::default(), Extra::Rings, true, None, 600),
            ],
        )
    });
    assert!(t.translated_steps > 100_000, "too little ran translated: {t:?}");
}

/// Pairs whose second is a branch, an `XCC` for the bundle after them (`L3-XCC-9F`) or a push or a pop of both stacks, in
/// block repeats and out of them: in blocks, each of them.
#[test]
fn seconds_that_decide_run_as_interpreted() {
    let t = rev2(|| {
        sum(
            "pairs",
            [
                run_away(0x7829_0081, 1500, Shape::default(), Extra::Pairs, false, None, 500),
                run_away(0x7829_0082, 1500, Shape::default(), Extra::Pairs, true, None, 500),
            ],
        )
    });
    let patterns: std::collections::BTreeSet<&str> = t
        .rows
        .iter()
        .map(|r| ngfxe_isa_c55x::table::ROWS[usize::from(*r)].bits)
        .collect();
    for want in [
        "0000010E xCCCCCCC LLLLLLLL",
        "0000011E LLLLLLLL LLLLLLLL",
        "0101000E XXXX0101",
        "0101000E YYYY0100",
    ] {
        assert!(patterns.contains(want), "no block held {want}: {:?}", syntaxes(&t));
    }
    assert!(
        patterns.iter().any(|p| p.starts_with("10011111")),
        "no block held an XCC for the bundle after its pair: {:?}",
        syntaxes(&t)
    );
    assert!(t.translated_steps > 100_000, "too little ran translated: {t:?}");
}

/// Loops of many iterations over pointers near the MMRs' end, a slow range and the program's own code.
#[test]
fn loops_run_as_interpreted() {
    let t = rev2(|| {
        sum(
            "loops",
            [
                run_away(0x7829_0031, 240, Shape::default(), Extra::Loops, false, None, 1_500),
                run_away(0x7829_0032, 240, Shape::default(), Extra::Loops, true, None, 1_500),
            ],
        )
    });
    assert!(t.translated_steps > 100_000, "too little ran translated: {t:?}");
}

/// The extended registers' rows, all seven among the blocks', the pointers' pages changing.
#[test]
fn extended_registers_run_as_interpreted() {
    let t = rev2(|| {
        sum(
            "extended registers",
            [
                run_away(0x7829_0041, 600, Shape::default(), Extra::Extended, false, None, 1_000),
                run_away(0x7829_0042, 400, Shape::default(), Extra::Extended, true, None, 1_000),
                run_away_wire(
                    0x7829_0043,
                    200,
                    Shape::default(),
                    Extra::Extended,
                    true,
                    None,
                    1_000,
                    true,
                    false,
                ),
            ],
        )
    });
    let patterns: std::collections::BTreeSet<&str> = t
        .rows
        .iter()
        .map(|r| ngfxe_isa_c55x::table::ROWS[usize::from(*r)].bits)
        .collect();
    for want in [
        "10010000 XXXXYYYY",
        "11101100 MMMMMMMM YYYY1110",
        "11101101 MMMMMMMM YYYY1111",
        "11101101 MMMMMMMM XXXX0101",
        "0101000E XXXX0101",
        "0101000E YYYY0100",
    ] {
        assert!(patterns.contains(want), "no block held {want}: {:?}", syntaxes(&t));
    }
    assert!(t.translated_steps > 100_000, "too little ran translated: {t:?}");
}

/// A RAM past page 0, its words read through the ports, refused, or in the 80 K preset's window: pointers and code in
/// page 1.
#[test]
fn a_ram_past_page_0_runs_as_interpreted() {
    let t = rev2(|| {
        let mut runs = Vec::new();
        for (seed, io) in [
            (0x7829_0051u64, Extra::None),
            (0x7829_0052, Extra::Filters),
            (0x7829_0053, Extra::Extended),
        ] {
            for whole in [false, true] {
                runs.push(wide::over_the_ram(whole, || {
                    run_away(seed, 120, Shape::default(), io, true, None, 600)
                }));
            }
        }
        // the 80 K preset's window, page 1 in the lent bytes
        for (seed, io, cyc) in [
            (0x7829_0054u64, Extra::Filters, true),
            (0x7829_0055, Extra::Extended, true),
            (0x7829_0056, Extra::Loops, false),
            (0x7829_0057, Extra::None, false),
        ] {
            runs.push(wide::over_the_preset(seed, 160, io, cyc, None, false, Safe::new));
        }
        sum("a RAM past page 0", runs)
    });
    assert!(t.far_ram > 100, "too little read past page 0: {t:?}");
    assert!(t.high_steps > 5_000, "too little ran from code past page 0: {t:?}");
}

/// The desktop executor, blocks linked in every other run ([`CHAINS`]), and the makings done away and through the wire.
#[test]
fn the_desktop_executor_and_the_wire_run_as_interpreted() {
    let only = case::only_case();
    let t = rev2(|| {
        let mut runs = Vec::new();
        for (i, (seed, cases, io, cyc, shape)) in [
            (0x7829_0061u64, 200u32, Extra::Filters, true, Shape::default()),
            (0x7829_0062, 200, Extra::Filters, false, Shape::default()),
            (0x7829_0063, 160, Extra::Extended, true, Shape::default()),
            (0x7829_0064, 160, Extra::Loops, true, Shape::default()),
            (0x7829_0065, 160, Extra::Calls, true, Shape::default()),
            (0x7829_0066, 160, Extra::Ports, true, KINDS),
            (0x7829_0067, 160, Extra::None, true, KINDS),
            (0x7829_0069, 400, Extra::Rings, true, Shape::default()),
            (0x7829_006A, 400, Extra::Pairs, true, Shape::default()),
        ]
        .into_iter()
        .enumerate()
        {
            CHAINS.set(i % 2 == 0);
            let mut t = Tally::default();
            for k in (0..cases).filter(|k| only.is_none_or(|o| o == *k)) {
                let exec = Native::new(NativeOptions {
                    log_writes: true,
                    ..NativeOptions::default()
                })
                .unwrap();
                one_case_over::<Ram64K, _>(
                    seed,
                    k,
                    shape,
                    k % 4 != 0,
                    2_000,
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
            CHAINS.set(false);
            runs.push(t);
        }
        runs.push(run_away_wire(
            0x7829_0068,
            160,
            KINDS,
            Extra::Filters,
            true,
            Some(Schedule::Delay(3)),
            1_000,
            true,
            false,
        ));
        sum("the desktop executor and the wire", runs)
    });
    assert!(t.translated_steps > 300_000, "too little ran translated: {t:?}");
    assert!(t.hops > 1_000, "too few blocks gone on to: {t:?}");
    assert!(t.wire > 100 && t.wire_differ == 0, "the wire's makings: {t:?}");
}

/// Every MMR read and written under `mmap()` and through a pointer: a loop over one address that loads it, stores a
/// value there and loads it again, exact on both sides wherever the interpreter goes on.
#[test]
fn every_mmr_reads_and_writes_as_interpreted() {
    // MOV Smem, AC0 (1010DDDD MMMMMMMM); MOV T1, Smem; mmap() after it
    let mut run_in_blocks = 0;
    for mmr in 0..0x60u8 {
        for (through, value) in [(false, 0x0005u16), (false, 0x7FFF), (true, 0x1234), (true, 0xFFFF)] {
            let code: Vec<u8> = if through {
                // MOV *AR3, AC0; MOV T1, *AR3; MOV *AR3, AC1; ADD #1, T1; B L7 back
                vec![0xA0, 0x61, 0xC5, 0x61, 0xA1, 0x61, 0x40, 0x15, 0x4A, 0x76]
            } else {
                // MOV mmap(@mmr), AC0; MOV T1, mmap(@mmr); MOV mmap(@mmr), AC1; ADD #1, T1; B L7 back
                let m = mmr << 1;
                vec![0xA0, m, 0x98, 0xC5, m, 0x98, 0xA1, m, 0x98, 0x40, 0x15, 0x4A, 0x73]
            };
            let (mut a, mut b, mut ba, mut bb) = rev2(|| loop_case(1));
            for bus in [&mut ba, &mut bb] {
                let at = synth::CODE as usize;
                bus.ram[at..at + code.len()].copy_from_slice(&code);
            }
            for c in [&mut a, &mut b] {
                let r = c.regs_mut();
                r.arh = [0; 8];
                r.dph = 0;
                r.ar[3] = u16::from(mmr);
                r.st[2] &= !0x1FF;
                r.t[1] = value;
            }
            let mut xl: Dispatcher<Safe, Ram64K> = Dispatcher::of(
                Safe::new(),
                DispatchOptions {
                    hot: 1,
                    ..DispatchOptions::default()
                },
            );
            run_in_blocks += lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut xl, 200)
                .unwrap_or_else(|e| panic!("MMR {mmr:#04x}, through a pointer {through}, {value:#06x}: {e}"));
            assert_eq!(a.stopped(), b.stopped(), "MMR {mmr:#04x}");
        }
    }
    println!("xlat_synth rev2 the MMRs: {run_in_blocks} bundles run translated");
    assert!(run_in_blocks > 10_000, "too little ran translated: {run_in_blocks}");
}

/// The first words of page 1 are memory (the MMRs lie in page 0 alone): over the 80 K preset a loop there runs in blocks
/// through the lent bytes. The words past the RAM stay the interpreter's.
#[test]
fn the_first_words_of_page_1_are_the_blocks() {
    // MOV *AR0 << #16, AC0; MOV T0, *AR1; ADD #1, T0; B L7 back
    const LOOP: [u8; 8] = [0xB0, 0x01, 0xC4, 0x21, 0x40, 0x14, 0x4A, 0x78];
    for (read, write, blocks) in [
        (0x0005u16, 0x0045u16, true),
        (0x005F, 0x0060, true),
        (0x4005, 0x4006, false),
    ] {
        let (mut a, mut b, mut ba, mut bb) = rev2(|| {
            let (a, b, ba, _) = loop_case(1);
            let mut mem = ba.mem.0.clone();
            mem.put_prog(synth::CODE, &LOOP);
            let bus = SynthBus::sized(
                &mem,
                Wide {
                    words: Ram80K::RAM_WORDS,
                    lent: Ram80K::WINDOW_BYTES,
                    whole: true,
                },
            );
            (a, b, bus.clone(), bus)
        });
        for c in [&mut a, &mut b] {
            let r = c.regs_mut();
            (r.arh, r.ar[0], r.ar[1]) = ([1; 8], read, write);
            r.st[2] &= !0x1FF;
        }
        let mut xl = Dispatcher::<_, Ram80K>::of(
            Safe::new(),
            DispatchOptions {
                hot: 1,
                ..DispatchOptions::default()
            },
        );
        let ran = lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut xl, 800).unwrap();
        println!(
            "xlat_synth rev2 words {read:04X} and {write:04X} of page 1: {ran} of 800 bundles in blocks, {} reads and {} writes",
            bb.fast_reads, bb.fast_writes
        );
        if blocks {
            assert!(
                ran > 780 && bb.fast_reads > 190 && bb.fast_writes > 190,
                "left to the interpreter: {ran}"
            );
        } else {
            assert_eq!((bb.fast_reads, bb.fast_writes), (0, 0), "past the RAM");
        }
    }
}

/// Runs `MPYM *AR0, *(CDP+T0), AC0 || SWAP T0, T2` in a loop that steps AR0 by `step` under `mask` before it, CDP around
/// a ring of 22 words and the registers a small AR0 stands on each a value of its own; the bundles run in blocks, of 900, and the
/// blocks' side exits.
fn read_by_a_counter<R: Geometry>(step: u16, mask: u8) -> (u64, u64)
where
    Safe: Executor<C55x<R>>,
{
    let [hi, lo] = step.to_be_bytes();
    // ADD #step, AR0; AND #mask, AR0; MPYM *AR0, *(CDP+T0), AC0 || SWAP T0, T2; B L7 back
    let code = [
        0x7B, hi, lo, 0x88, 0x18, mask, 0x88, 0xD1, 0x01, 0x03, 0x5F, 0x04, 0x4A, 0x72,
    ];
    let (mut a, mut b, mut ba, mut bb) = rev2(|| loop_case(1));
    for bus in [&mut ba, &mut bb] {
        let at = synth::CODE as usize;
        bus.ram[at..at + code.len()].copy_from_slice(&code);
    }
    for c in [&mut a, &mut b] {
        let r = c.regs_mut();
        (r.arh, r.cdph, r.ar[0], r.cdp) = ([0; 8], 0, 0, 2);
        (r.t[0], r.t[2], r.bk[2], r.bsa[4]) = (21, 8, 22, 0x706D);
        (r.ier, r.ifr) = ([0x0F04, 0], [0x20A8, 0]);
        // CDP alone circular
        r.st[2] = r.st[2] & !0x1FF | 0x100;
    }
    let mut xl: Dispatcher<Safe, R> = Dispatcher::of(
        Safe::new(),
        DispatchOptions {
            hot: 1,
            ..DispatchOptions::default()
        },
    );
    let ran = lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut xl, 900)
        .unwrap_or_else(|e| panic!("step {step:#x}, mask {mask:#x}: {e}"));
    let sides = xl.stats.exits[2];
    println!(
        "xlat_synth rev2 a word by a counter, step {step:#x}, mask {mask:#x}: {ran} of 900 bundles in blocks, {sides} side exits"
    );
    (ran, sides)
}

/// A multiply through a pointer the block steps as a counter reads the register the pointer stands on, one of the first
/// eight, or memory, without leaving the block; a register past them is another block's or the interpreter's.
#[test]
fn a_word_read_by_a_counter_stays_in_its_block() {
    for (ran, sides) in [
        read_by_a_counter::<Ram64K>(1, 0x07),
        read_by_a_counter::<Ram80K>(1, 0x07),
        // a register and a word of the memory in turn
        read_by_a_counter::<Ram64K>(0x81, 0x87),
        read_by_a_counter::<Ram80K>(0x81, 0x87),
    ] {
        assert!(ran > 860 && sides < 20, "{ran} bundles in blocks, {sides} side exits");
    }
    // half the 225 passes on the registers at 8 to 15; then registers past them, and memory every fourth
    for (step, mask, least) in [(1, 0x0F, 90), (0x20, 0x7F, 90)] {
        let (_, sides) = read_by_a_counter::<Ram80K>(step, mask);
        assert!(
            sides > least,
            "a register past the first eight read in the block: {sides}"
        );
    }
}

/// `MOV [uns(]Smem[)] << #SHIFTW, ACx` past bit 23 runs in blocks, under every mode of the D unit it reads.
#[test]
fn a_load_shifted_past_bit_23_runs_in_blocks() {
    for (k, unsigned) in (24..=31u8).flat_map(|k| [(k, 0u8), (k, 1)]) {
        for modes in 0..8 {
            // MOV [uns(]*AR3+[)] << #k, AC0; ADD #1, T0; B L7 back
            let code = [0xF9, 0x63, unsigned << 7 | k, 0x08, 0x40, 0x14, 0x4A, 0x78];
            let (mut a, mut b, mut ba, mut bb) = rev2(|| loop_case(1));
            for bus in [&mut ba, &mut bb] {
                let at = synth::CODE as usize;
                bus.ram[at..at + code.len()].copy_from_slice(&code);
            }
            for c in [&mut a, &mut b] {
                let r = c.regs_mut();
                r.arh = [0; 8];
                r.ar[3] = 0x9000;
                r.st[2] &= !0x1FF;
                for (i, m) in [Mode::Sxmd, Mode::M40, Mode::Satd].into_iter().enumerate() {
                    ngfxe_cpu_c55x::status::set(StatusLayout::Rev2, r, m, modes >> i & 1 != 0);
                }
            }
            let mut xl: Dispatcher<Safe, Ram64K> = Dispatcher::of(
                Safe::new(),
                DispatchOptions {
                    hot: 1,
                    ..DispatchOptions::default()
                },
            );
            let ran = lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut xl, 300)
                .unwrap_or_else(|e| panic!("<< {k}, unsigned {unsigned}, modes {modes}: {e}"));
            assert!(
                ran > 280,
                "left to the interpreter: << {k}, unsigned {unsigned}, modes {modes}: {ran}"
            );
        }
    }
}

/// A dispatcher taken to another core (`Blocks::rebind`) runs it only where its model is that of the blocks it holds.
#[test]
fn a_dispatcher_keeps_to_the_model_of_its_blocks() {
    let run = |xl: &mut Dispatcher<Safe, Ram64K>, model| {
        MODEL.set(model);
        let (mut a, mut b, mut ba, mut bb) = loop_case(1);
        MODEL.set(RefModel::Lead3Mdp);
        lockstep(&mut a, &mut b, &mut ba, &mut bb, xl, 100).unwrap()
    };
    let new = || {
        Dispatcher::<Safe, Ram64K>::of(
            Safe::new(),
            DispatchOptions {
                hot: 1,
                ..DispatchOptions::default()
            },
        )
    };
    let (mut one, mut other) = (new(), new());
    let moved = |xl: &mut Dispatcher<Safe, Ram64K>| Blocks::<SynthBus>::rebind(xl);
    assert!(run(&mut one, RefModel::Rev2) > 90);
    moved(&mut one);
    assert_eq!(run(&mut one, RefModel::Lead3Mdp), 0);
    moved(&mut one);
    assert!(run(&mut one, RefModel::Rev2) > 90);
    assert!(run(&mut other, RefModel::Lead3Mdp) > 90);
    moved(&mut other);
    assert_eq!(run(&mut other, RefModel::Rev2), 0);
}
